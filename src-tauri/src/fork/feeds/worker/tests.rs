use super::super::fetch::builder;
use super::super::test_server::{reply_with, serve};
use super::*;

const FEED: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Blog</title><link>https://example.com/</link>
<item><title>One</title><guid>1</guid></item><item><title>Two</title><guid>2</guid></item></channel></rss>"#;

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
}

fn timing(store: &Store, feed: i64) -> schedule::Timing {
    store.timings().unwrap().into_iter().find(|t| t.feed == feed).unwrap()
}

#[test]
fn a_failing_feed_slows_down_without_holding_up_the_others() {
    let server = serve(vec![
        ("/ok", reply_with("200 OK", "ETag: \"e1\"\r\n", FEED.as_bytes())),
        ("/broken", reply_with("500 Internal Server Error", "", b"")),
        ("/gone", reply_with("410 Gone", "", b"")),
        ("/moved", reply_with("301 Moved Permanently", "Location: /ok2\r\n", b"")),
        ("/ok2", reply_with("200 OK", "", FEED.as_bytes())),
    ]);
    let mut store = Store::memory().unwrap();
    let ids: Vec<i64> =
        ["/ok", "/broken", "/gone", "/moved"].iter().map(|p| store.add_feed(&format!("{}{p}", server.base), 1000).unwrap()).collect();
    let client = builder().no_proxy().build().unwrap();
    assert_eq!(schedule::due_now(&store.timings().unwrap(), 1000).len(), 4, "new feeds are all due");

    let mut reports = block_on(round(&mut store, &client, ids.clone()));
    reports.sort_by_key(|r| r.feed);
    assert_eq!(reports[0], Report { feed: ids[0], added: 2, changed: 0, ..Report::default() });
    assert_eq!(reports[1].error.as_deref(), Some("failed"));
    assert_eq!(reports[2].error.as_deref(), Some("gone"));
    assert_eq!(reports[3].added, 2);

    let (ok, broken, gone) = (timing(&store, ids[0]), timing(&store, ids[1]), timing(&store, ids[2]));
    assert_eq!((ok.failures, broken.failures), (0, 1));
    assert!(schedule::due(&broken).unwrap() >= broken.tried_at.unwrap() + 3600, "one failure doubles the wait");
    assert!(gone.suspended && schedule::due(&gone).is_none());
    assert_eq!(store.request(ids[0]).unwrap().unwrap().1.etag.as_deref(), Some("\"e1\""));
    assert_eq!(store.request(ids[3]).unwrap().unwrap().0, format!("{}/ok2", server.base), "the moved feed keeps its new address");

    // The next round sends what the last copy came with, and a success clears the failures.
    let again = block_on(round(&mut store, &client, vec![ids[0]]));
    assert_eq!(again[0].added, 0);
    let request = server.requests.lock().unwrap().iter().rev().find(|r| r.starts_with("GET /ok ")).cloned().unwrap();
    assert!(request.to_ascii_lowercase().contains("if-none-match: \"e1\""), "{request}");
}

#[test]
fn a_round_fetches_many_feeds_a_few_at_a_time() {
    let server = serve(vec![("/feed", reply_with("200 OK", "", FEED.as_bytes()))]);
    let mut store = Store::memory().unwrap();
    let ids: Vec<i64> = (0..10).map(|i| store.add_feed(&format!("{}/feed?{i}", server.base), 1000).unwrap()).collect();
    let client = builder().no_proxy().build().unwrap();
    let reports = block_on(round(&mut store, &client, ids));
    assert_eq!(reports.len(), 10);
    assert!(reports.iter().all(|r| r.added == 2 && r.error.is_none()));
    assert!(schedule::due_now(&store.timings().unwrap(), unix_now()).is_empty(), "nothing is due right after");
}

#[test]
fn the_loop_fetches_what_is_due_answers_a_request_and_ends_with_its_mailbox() {
    let server = serve(vec![("/feed", reply_with("200 OK", "", FEED.as_bytes()))]);
    let store = Store::memory().unwrap();
    let feed = store.add_feed(&format!("{}/feed", server.base), 1000).unwrap();
    let client = builder().no_proxy().build().unwrap();
    let (tx, rx) = unbounded_channel();
    let told = std::sync::Arc::new(Mutex::new(Vec::<Vec<Report>>::new()));
    let seen = told.clone();
    tx.send(Ask::Wake).unwrap();
    tx.send(Ask::Refresh(Some(feed))).unwrap();
    drop(tx);
    block_on(serve_loop(store, client, rx, move |r| seen.lock().unwrap().push(r.to_vec())));
    let told = told.lock().unwrap();
    assert_eq!(told.len(), 2, "the due round, then the asked one");
    assert_eq!(told[0][0].added, 2);
    assert_eq!(told[1][0], Report { feed, added: 0, changed: 0, ..Report::default() });
}

async fn serve_loop(store: Store, client: reqwest::Client, rx: UnboundedReceiver<Ask>, tell: impl Fn(&[Report])) {
    super::serve(store, client, rx, tell).await
}

/// What the reader costs, as the app's meter counts it (Windows): a first round over 100 feeds of 50 articles from a local server,
/// then the fetching thread at rest, then the size of a database after a month of 100 feeds giving 10 new articles a day each.
/// Ignored by default: run `cargo test --lib feeds::worker::tests::cost -- --ignored --nocapture`.
#[test]
#[ignore = "measures for half a minute"]
#[cfg(windows)]
fn cost() {
    use std::time::{Duration, Instant};
    let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(18);
    let items: String = (0..50)
        .map(|i| format!("<item><title>Article {i}</title><link>https://example.com/{i}</link><guid>{i}</guid><description>&lt;p&gt;{text}&lt;/p&gt;</description></item>"))
        .collect();
    let body = format!(r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Feed</title><link>https://example.com/</link>{items}</channel></rss>"#);
    let server = serve(vec![("/feed", reply_with("200 OK", "", body.as_bytes()))]);
    let dir = std::env::temp_dir().join(format!("holmlet-feeds-cost-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("feeds.db")).unwrap();
    for i in 0..100 {
        store.add_feed(&format!("{}/feed?{i}", server.base), 0).unwrap();
    }
    let client = builder().no_proxy().build().unwrap();
    let memory_before = app_memory_kb();
    let (tx, rx) = unbounded_channel();
    let (told_tx, told_rx) = std::sync::mpsc::channel();
    let started = Instant::now();
    let worker = std::thread::spawn(move || {
        crate::fork::meter::task("feeds");
        block_on(super::serve(store, client, rx, move |r: &[Report]| {
            let _ = told_tx.send(r.iter().map(|x| x.added).sum::<usize>());
        }));
    });
    let added = told_rx.recv_timeout(Duration::from_secs(120)).expect("the first round ends");
    let round = started.elapsed();
    let memory_after = app_memory_kb();

    // At rest: every feed was just fetched, the next is due in half an hour.
    std::thread::sleep(Duration::from_secs(2));
    let (cpu0, wake0) = feeds_thread();
    let rest = Duration::from_secs(20);
    std::thread::sleep(rest);
    let (cpu1, wake1) = feeds_thread();
    drop(tx);
    worker.join().unwrap();

    // A month: each feed lists its 20 newest articles, 10 of them new each day; the purge runs daily.
    let month = dir.join("month.db");
    let mut store = Store::open(&month).unwrap();
    let feeds: Vec<i64> = (0..100).map(|i| store.add_feed(&format!("https://site{i}.example/feed"), 0).unwrap()).collect();
    let html = format!("<p>{text}</p>");
    for day in 0..30i64 {
        let now = 1_797_000_000 + day * 86_400;
        for &feed in &feeds {
            let entries = (day * 10..day * 10 + 20)
                .map(|n| super::super::fetch::Entry {
                    id: n.to_string(),
                    title: Some(format!("Article {n}")),
                    author: None,
                    published: Some(now - (day * 10 + 20 - n) * 600),
                    updated: None,
                    link: Some(format!("https://site.example/{n}")),
                    summary: None,
                    content: Some(html.clone()),
                    attachments: Vec::new(),
                })
                .collect();
            let feed_data = super::super::fetch::Feed { title: Some("Site".into()), site: None, icon: None, ttl: None, entries };
            store.save(feed, &feed_data, now).unwrap();
        }
        store.purge(now, super::super::store::Keep::default()).unwrap();
    }
    let articles = store.articles(&super::super::store::ArticleQuery { limit: 500, ..Default::default() }).unwrap().len();
    drop(store);
    let size_mb = std::fs::metadata(&month).unwrap().len() as f64 / 1_048_576.0;

    println!("first round: {added} articles from 100 feeds in {:.0} ms", round.as_secs_f64() * 1000.0);
    println!("app memory: {} KB before, {} KB after the round (private working set)", memory_before, memory_after);
    println!(
        "at rest over {} s: {:.1} ms of CPU ({:.4} % of one core), {} wake-ups",
        rest.as_secs(),
        cpu1 - cpu0,
        (cpu1 - cpu0) / rest.as_millis() as f64 * 100.0,
        wake1 - wake0
    );
    println!("a month of 100 feeds × 10 articles a day: {size_mb:.1} MB ({articles} articles on the first page of 500)");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(added, 5000);
    assert!(wake1 - wake0 <= 2, "the thread sleeps at rest");
}

/// The fetching thread's CPU time (ms) and wake-ups so far, from the meter.
#[cfg(windows)]
fn feeds_thread() -> (f64, u64) {
    let reading = serde_json::to_value(crate::fork::meter::read()).unwrap();
    let thread = reading["threads"].as_array().unwrap().iter().find(|t| t["name"] == "feeds").expect("the feeds thread is named");
    (thread["cpuMs"].as_f64().unwrap(), thread["wakeups"].as_u64().unwrap())
}

/// This process's private working set, in KB.
#[cfg(windows)]
fn app_memory_kb() -> u64 {
    let reading = serde_json::to_value(crate::fork::meter::read()).unwrap();
    let me = std::process::id();
    let process = reading["processes"].as_array().unwrap().iter().find(|p| p["pid"] == me).expect("this process is read");
    process["privateWorkingSetKb"].as_u64().unwrap()
}
