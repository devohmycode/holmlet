//! The thread that fetches feeds in the background, named `feeds` for the meter.
//!
//! It writes the fetches to the database; the page's own connection (commands.rs) only reads and marks articles read or
//! starred. The pages ask for a fetch through `holmlet_feeds_refresh`, which only sends it a message. It sleeps until the next feed falls due (schedule.rs), fetches the feeds due, four at a time, keeps the results, and
//! tells the pages what changed (`feeds://updated`, one report per feed). Asked to, it fetches one feed or all of them at once.
//!
//! It starts with the app only when the database exists, so an app that never used the reader pays nothing; else the first
//! request starts it. While the PC sleeps nothing runs; on waking, the feeds overdue are fetched after a short grace, so the
//! network is back first. It ends with the process.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinSet;

use super::fetch::{self, Fetch};
use super::schedule;
use super::store::{Keep, Report, Store};

/// The event the pages hear after each round of fetches: `Report[]`, one per feed fetched.
pub const UPDATED: &str = "feeds://updated";
/// Fetches running at once.
pub const AT_ONCE: usize = 4;
/// The wait after waking from sleep before fetching.
const GRACE: Duration = Duration::from_secs(20);
/// How often the purge runs.
const PURGE_EVERY: i64 = 6 * 3600;

enum Ask {
    /// Re-read the schedule after an import. New feeds are already due.
    Wake,
    /// Fetch this feed now, or every feed.
    Refresh(Option<i64>),
}

static WORKER: OnceLock<Mutex<Option<UnboundedSender<Ask>>>> = OnceLock::new();

pub(crate) fn database(app: &AppHandle) -> Option<PathBuf> {
    crate::portable::app_data_dir(app).ok().map(|dir| dir.join("feeds.db"))
}

/// Starts the worker with the app when the reader has been used before.
pub fn spawn(app: AppHandle) {
    if database(&app).is_some_and(|path| path.exists()) {
        let _ = worker(&app);
    }
}

/// The worker's mailbox, starting it first if needed.
fn worker(app: &AppHandle) -> Result<UnboundedSender<Ask>, String> {
    let mut slot = WORKER.get_or_init(|| Mutex::new(None)).lock().map_err(|_| "failed".to_string())?;
    if let Some(tx) = slot.as_ref().filter(|tx| !tx.is_closed()) {
        return Ok(tx.clone());
    }
    let path = database(app).ok_or("app-data")?;
    let (tx, rx) = unbounded_channel();
    let app = app.clone();
    std::thread::Builder::new()
        .name("feeds".into())
        .spawn(move || run(app, path, rx))
        .map_err(|_| "failed".to_string())?;
    *slot = Some(tx.clone());
    Ok(tx)
}

/// Wake a sleeping worker without forcing a second fetch of every imported feed.
pub(super) fn wake(app: &AppHandle) -> Result<(), String> {
    worker(app)?.send(Ask::Wake).map_err(|_| "failed".to_string())
}

/// Fetches the feed now, or every feed when none is given.
#[tauri::command]
pub fn holmlet_feeds_refresh(app: AppHandle, feed: Option<i64>) -> Result<(), String> {
    worker(&app)?.send(Ask::Refresh(feed)).map_err(|_| "failed".to_string())
}

fn run(app: AppHandle, path: PathBuf, rx: UnboundedReceiver<Ask>) {
    crate::fork::meter::task("feeds");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let store = match Store::open(&path) {
        Ok(store) => store,
        Err(e) => return eprintln!("[feeds] {}: {e}", path.display()),
    };
    let Ok(client) = fetch::client() else { return };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    runtime.block_on(serve(store, client, rx, |reports| {
        let _ = app.emit(UPDATED, reports);
    }));
}

/// The worker's loop, until its mailbox closes.
async fn serve(mut store: Store, client: reqwest::Client, mut rx: UnboundedReceiver<Ask>, tell: impl Fn(&[Report])) {
    let mut purged = 0;
    loop {
        let now = unix_now();
        let timings = store.timings().unwrap_or_default();
        let due = schedule::due_now(&timings, now);
        if !due.is_empty() {
            let reports = round(&mut store, &client, due).await;
            tell(&reports);
            continue;
        }
        if now - purged >= PURGE_EVERY {
            let _ = store.purge(now, Keep::default());
            purged = now;
        }
        let wait = schedule::next(&timings).map_or(3600, |at| (at - now).clamp(1, 3600));
        let until = now + wait;
        tokio::select! {
            ask = rx.recv() => match ask {
                None => return,
                Some(Ask::Wake) => continue,
                Some(Ask::Refresh(feed)) => {
                    let feeds = match feed {
                        Some(feed) => vec![feed],
                        None => timings.iter().filter(|t| !t.suspended).map(|t| t.feed).collect(),
                    };
                    let reports = round(&mut store, &client, feeds).await;
                    tell(&reports);
                }
            },
            _ = tokio::time::sleep(Duration::from_secs(wait as u64)) => {
                // The clock ran on much longer than the wait: the PC slept. Let the network come back first.
                if unix_now() > until + 120 {
                    tokio::time::sleep(GRACE).await;
                }
            }
        }
    }
}

/// Fetches the feeds, `AT_ONCE` at a time, and keeps each result as it arrives.
pub(crate) async fn round(store: &mut Store, client: &reqwest::Client, feeds: Vec<i64>) -> Vec<Report> {
    let requests: Vec<_> =
        feeds.into_iter().filter_map(|feed| store.request(feed).ok().flatten().map(|(address, known)| (feed, address, known))).collect();
    let mut queue = requests.into_iter();
    let mut running: JoinSet<(i64, Result<Fetch, String>)> = JoinSet::new();
    let mut reports = Vec::new();
    loop {
        while running.len() < AT_ONCE {
            let Some((feed, address, known)) = queue.next() else { break };
            let client = client.clone();
            running.spawn(async move { (feed, fetch::fetch(&client, &address, &known).await) });
        }
        let Some(done) = running.join_next().await else { break };
        let Ok((feed, result)) = done else { continue };
        match store.record(feed, result, unix_now()) {
            Ok(report) => reports.push(report),
            Err(e) => eprintln!("[feeds] record {feed}: {e}"),
        }
    }
    reports
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests;
