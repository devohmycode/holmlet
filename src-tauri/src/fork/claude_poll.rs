//! Claude's quota refresh policy. Only the main window owns a polling timer.
const SECOND: u64 = 1000;

pub fn interval_ms(seconds: Option<u64>) -> u64 {
    match seconds {
        Some(s @ (30 | 60 | 120 | 300 | 600)) => s * SECOND,
        _ => 60 * SECOND,
    }
}

/// A change of frequency applies immediately to successful cached readings, including
/// those stored by versions with a five-minute minimum. Never shorten a failed poll's pause.
pub fn cached_until(saved: u64, read_at: u64, successful: bool, interval: u64) -> u64 {
    if successful {
        read_at.saturating_add(interval)
    } else {
        saved
    }
}

#[derive(Default)]
pub struct Retries(u32);

impl Retries {
    pub fn delay(&mut self, error: Option<&str>, server_ms: Option<u64>, interval: u64) -> Option<u64> {
        if !matches!(error, Some("rate-limited" | "offline" | "failed")) {
            self.0 = 0;
            return None;
        }
        let delay = (30 * SECOND * (1 << self.0)).min(interval);
        self.0 = (self.0 + 1).min(5);
        // Keep a longer server deadline, even when the user chose a shorter interval.
        Some(delay.max(server_ms.unwrap_or(0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_changes_do_not_shorten_a_pause() {
        assert_eq!(interval_ms(None), 60_000);
        assert_eq!(interval_ms(Some(1)), 60_000);
        assert_eq!(interval_ms(Some(600)), 600_000);
        assert_eq!(cached_until(301_000, 1_000, true, 60_000), 61_000);
        assert_eq!(cached_until(301_000, 1_000, false, 30_000), 301_000);
    }

    #[test]
    fn adaptive_delay_honors_the_server_and_resets_after_success() {
        let mut r = Retries::default();
        for expected in [30_000, 60_000, 120_000, 120_000] {
            assert_eq!(r.delay(Some("rate-limited"), None, 120_000), Some(expected));
        }
        assert_eq!(r.delay(Some("failed"), Some(420_000), 60_000), Some(420_000));
        assert_eq!(r.delay(None, None, 60_000), None);
        assert_eq!(r.delay(Some("offline"), None, 60_000), Some(30_000));
        assert_eq!(r.delay(Some("claude-expired"), None, 60_000), None);
        assert_eq!(r.delay(Some("rate-limited"), Some(75_000), 30_000), Some(75_000));
    }
}
