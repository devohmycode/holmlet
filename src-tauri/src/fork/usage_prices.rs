//! Anonymous, shared price lookup. The network request has no inputs from the log reader.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

const DAY: u64 = 86_400_000;
const LIMIT: usize = 16 * 1024 * 1024;
const THRESHOLDS: [u64; 3] = [100_000, 200_000, 272_000];

pub fn prompt_band(prompt: u64) -> u8 {
    THRESHOLDS.partition_point(|&limit| prompt > limit) as u8
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rates {
    input: f64,
    output: f64,
    #[serde(alias = "cache_read", skip_serializing_if = "Option::is_none")]
    cache_read: Option<f64>,
    #[serde(alias = "cache_write", skip_serializing_if = "Option::is_none")]
    cache_write: Option<f64>,
}

impl Rates {
    fn valid(&self) -> bool {
        let valid = |v: f64| v > 0.0 && v <= 10_000.0;
        valid(self.input) && valid(self.output) && self.cache_read.is_none_or(valid) && self.cache_write.is_none_or(valid)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Tier {
    band: u8,
    prices: Rates,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Price {
    #[serde(flatten)]
    base: Rates,
    #[serde(skip_serializing_if = "Option::is_none")]
    above: Option<Tier>,
}

impl Price {
    fn valid(&self) -> bool {
        self.base.valid()
            && self
                .above
                .as_ref()
                .is_none_or(|t| (1..=THRESHOLDS.len()).contains(&(t.band as usize)) && t.prices.valid())
    }

    fn parse(cost: &serde_json::Value) -> Option<Self> {
        let base = serde_json::from_value(cost.clone()).ok()?;
        // models.dev also emits a legacy context_over_200k for 272K models. Explicit tiers win.
        let above = if let Some(tiers) = cost.get("tiers") {
            let [tier] = tiers.as_array()?.as_slice() else { return None };
            if tier["tier"]["type"] != "context" {
                return None;
            }
            let size = tier["tier"]["size"].as_u64()?;
            let band = THRESHOLDS.iter().position(|&s| s == size)? as u8 + 1;
            Some(Tier {
                band,
                prices: serde_json::from_value(tier.clone()).ok()?,
            })
        } else if let Some(tier) = cost.get("context_over_200k") {
            Some(Tier {
                band: 2,
                prices: serde_json::from_value(tier.clone()).ok()?,
            })
        } else {
            None
        };
        let price = Self { base, above };
        price.valid().then_some(price)
    }
}

type Prices = BTreeMap<String, Price>;

#[derive(Deserialize)]
struct Provider {
    models: BTreeMap<String, Model>,
}

#[derive(Deserialize)]
struct Model {
    #[serde(default)]
    cost: serde_json::Value,
}

#[derive(Deserialize)]
struct Catalog {
    openai: Provider,
    anthropic: Provider,
}

fn valid_id(id: &str) -> bool {
    id.len() <= 100
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-'))
}

fn parse(bytes: &[u8]) -> Option<Prices> {
    let catalog: Catalog = serde_json::from_slice(bytes).ok()?;
    let mut prices = Prices::new();
    for (provider, prefix) in [(catalog.openai, "gpt-"), (catalog.anthropic, "claude-")] {
        let before = prices.len();
        for (id, model) in provider.models {
            if valid_id(&id) && id.starts_with(prefix) {
                if let Some(price) = Price::parse(&model.cost) {
                    prices.insert(id, price);
                }
            }
        }
        if prices.len() == before {
            return None;
        }
    }
    Some(prices)
}

async fn download() -> Option<Prices> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut response = client
        .get("https://models.dev/api.json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > LIMIT {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    parse(&bytes)
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    updated_at: u64,
    prices: Prices,
}

impl Snapshot {
    fn load(path: &Path) -> Option<Self> {
        if std::fs::metadata(path).ok()?.len() > 1024 * 1024 {
            return None;
        }
        let mut data: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        data.prices
            .retain(|id, p| valid_id(id) && (id.starts_with("claude-") || id.starts_with("gpt-")) && p.valid());
        (!data.prices.is_empty()).then_some(data)
    }

    fn fresh(&self, now: u64) -> bool {
        self.updated_at != 0 && now.checked_sub(self.updated_at).is_some_and(|age| age < DAY)
    }
}

#[derive(Default)]
struct State {
    snapshot: Option<Snapshot>,
    failed_at: Option<u64>,
}

#[tauri::command]
pub async fn usage_prices(app: tauri::AppHandle) -> Snapshot {
    // All windows share one in-flight request. Token display and local scans run independently.
    static STATE: std::sync::OnceLock<tokio::sync::Mutex<State>> = std::sync::OnceLock::new();
    let mut state = STATE.get_or_init(Default::default).lock().await;
    let path = crate::portable::app_data_dir(&app).ok().map(|dir| dir.join("usage-prices-v1.json"));
    state.refresh(path.as_deref(), crate::now_ms(), download()).await
}

impl State {
    async fn refresh(&mut self, path: Option<&Path>, now: u64, fetch: impl std::future::Future<Output = Option<Prices>>) -> Snapshot {
        let data = self
            .snapshot
            .get_or_insert_with(|| path.and_then(Snapshot::load).unwrap_or_default());
        let paused = self.failed_at.and_then(|t| now.checked_sub(t)).is_some_and(|age| age < DAY / 24);
        if data.fresh(now) || paused {
            return data.clone();
        }
        if let Some(prices) = fetch.await {
            data.prices.extend(prices);
            data.updated_at = now;
            self.failed_at = None;
            if let (Some(path), Ok(bytes)) = (path, serde_json::to_vec(&data)) {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = crate::write_atomic(&path, &bytes);
            }
        } else {
            self.failed_at = Some(now);
        }
        data.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn thresholds_are_strict() {
        for (i, threshold) in THRESHOLDS.into_iter().enumerate() {
            assert_eq!(prompt_band(threshold), i as u8);
            assert_eq!(prompt_band(threshold + 1), i as u8 + 1);
        }
    }

    #[test]
    fn catalog_filters_bad_rows_and_uses_explicit_context_threshold() {
        let catalog = json!({
            "openai": {"models": {
                "gpt-6.3-astra": {"cost": {
                    "input": 8, "output": 40, "cache_read": 0.4,
                    "context_over_200k": {"input": 16, "output": 60},
                    "tiers": [{"input": 16, "output": 60, "cache_read": 0.8, "tier": {"type": "context", "size": 272000}}]
                }},
                "gpt-invalid": {"cost": {"input": 1, "output": -1}},
                "gpt-bad-band": {"cost": {"input": 1, "output": 1, "tiers": [{"input": 2, "output": 2, "tier": {"type": "context", "size": 999}}]}},
                "codex-auto-review": {"cost": {"input": 1, "output": 1}}
            }},
            "anthropic": {"models": {
                "claude-fable-5-2": {"cost": {"input": 8, "output": 40, "cache_read": 0.2, "cache_write": 10}},
                "gpt-wrong-provider": {"cost": {"input": 5, "output": 5}}
            }}
        });
        let prices = parse(&serde_json::to_vec(&catalog).unwrap()).unwrap();
        assert_eq!(prices.len(), 2);
        let tier = prices["gpt-6.3-astra"].above.as_ref().unwrap();
        assert_eq!(tier.band, 3);
        assert_eq!(tier.prices.cache_read, Some(0.8));
        let snapshot = Snapshot { updated_at: 123, prices };
        let wire = serde_json::to_value(snapshot).unwrap();
        assert_eq!(wire["prices"]["claude-fable-5-2"]["cacheWrite"], 10.0);
        let restored: Snapshot = serde_json::from_value(wire).unwrap();
        assert_eq!(restored.prices["claude-fable-5-2"].base.cache_read, Some(0.2));
        assert!(restored.fresh(123 + DAY - 1));
        assert!(!restored.fresh(123 + DAY));
        assert!(!restored.fresh(122));
        assert!(parse(b"not JSON").is_none());
        assert!(parse(br#"{"openai":{"models":{}},"anthropic":{"models":{}}}"#).is_none());
    }

    #[test]
    fn restart_offline_retry_and_recovery() {
        let dir = std::env::temp_dir().join(format!("crest-catalog-{}-{}", std::process::id(), crate::now_ms()));
        let path = dir.join("prices.json");
        let price = |value| Price::parse(&json!({"input":value,"output":40})).unwrap();
        let snapshot = |value| Some(Prices::from([("gpt-6.3-astra".into(), price(value))]));
        let file = Some(path.as_path());
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let mut first = State::default();
            first.refresh(file, DAY, async { snapshot(8) }).await;
            let mut state = State::default();
            let cached = state.refresh(file, DAY + 1, async { panic!("fresh cache") }).await;
            assert_eq!(cached.prices["gpt-6.3-astra"].base.input, 8.0);
            let stale = state.refresh(file, 2 * DAY, async { None }).await;
            assert_eq!(stale.updated_at, DAY);
            assert_eq!(stale.prices.len(), 1);
            state.refresh(file, 2 * DAY + 1, async { panic!("retry too early") }).await;
            let recovered = state.refresh(file, 2 * DAY + DAY / 24, async { snapshot(7) }).await;
            assert_eq!(recovered.prices["gpt-6.3-astra"].base.input, 7.0);
            assert_eq!(Snapshot::load(&path).unwrap().updated_at, recovered.updated_at);
        });
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "contacts models.dev"]
    fn live_catalog() {
        let prices = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(download())
            .unwrap();
        assert!(prices.contains_key("claude-fable-5-2"));
        assert_eq!(prices["gpt-6.3-astra"].above.as_ref().unwrap().band, 3);
        println!("{} validated prices", prices.len());
    }
}
