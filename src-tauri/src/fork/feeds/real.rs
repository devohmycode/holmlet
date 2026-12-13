//! Trying the reader on real feeds, over the network: each site's address goes through discovery, its first feed through a fetch
//! and the parser, and every article's HTML through the cleaning. Ignored by default (it needs the network and real sites change);
//! run it with `cargo test --lib real_feeds -- --ignored --nocapture`, which prints one line per site.

use super::{clean, discover, fetch};

/// The kinds of feed the reader must read: a site's address (found by discovery) or a feed's own.
const SITES: &[(&str, &str)] = &[
    ("WordPress", "https://wordpress.org/news/"),
    ("Ghost", "https://ghost.org/blog/"),
    ("Rust blog (Atom)", "https://blog.rust-lang.org/"),
    ("YouTube channel", "https://www.youtube.com/feeds/videos.xml?channel_id=UCsBjURrPoezykLs9EqgamOA"),
    ("Mastodon", "https://mastodon.social/@Mastodon"),
    ("GitHub releases", "https://github.com/tauri-apps/tauri/releases.atom"),
    ("Podcast", "https://feeds.npr.org/510289/podcast.xml"),
    ("JSON Feed", "https://www.jsonfeed.org/feed.json"),
    ("News, high volume", "https://feeds.bbci.co.uk/news/rss.xml"),
    ("Hacker News", "https://hnrss.org/frontpage"),
];

/** Sites that may refuse a reader they do not know: Reddit answers 429, or a 404 with an empty feed, to unsigned requests from
 *  some networks. Their failure is printed, not counted. */
const MAY_REFUSE: &[(&str, &str)] = &[("Reddit", "https://www.reddit.com/r/rust/.rss")];

#[test]
#[ignore = "needs the network"]
fn real_feeds() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let client = fetch::client().unwrap();
    let mut failed = Vec::new();
    for (strict, (name, address)) in SITES.iter().map(|s| (true, s)).chain(MAY_REFUSE.iter().map(|s| (false, s))) {
        let line = runtime.block_on(async {
            let found = discover::discover(address).await.map_err(|e| format!("discover: {e}"))?;
            let feed = found.first().ok_or("discover: no feed")?;
            let got = fetch::fetch(&client, &feed.url, &fetch::Validators::default()).await.map_err(|e| format!("fetch {}: {e}", feed.url))?;
            let fetch::Outcome::Fetched(parsed) = got.outcome else { return Err(format!("fetch {}: {:?}", feed.url, got.outcome)) };
            if parsed.entries.is_empty() {
                return Err(format!("{}: no article", feed.url));
            }
            let mut images = 0;
            for e in &parsed.entries {
                let html = e.content.as_deref().or(e.summary.as_deref()).unwrap_or("");
                let cleaned = clean::clean(html, e.link.as_deref().or(parsed.site.as_deref()).unwrap_or(&feed.url));
                assert!(!cleaned.contains("<script") && !cleaned.contains("javascript:"), "{name}: {cleaned}");
                images += cleaned.matches("<img").count();
            }
            let dated = parsed.entries.iter().filter(|e| e.published.or(e.updated).is_some()).count();
            let linked = parsed.entries.iter().filter(|e| e.link.is_some()).count();
            let attached = parsed.entries.iter().filter(|e| !e.attachments.is_empty()).count();
            let ids: std::collections::HashSet<_> = parsed.entries.iter().map(|e| &e.id).collect();
            Ok(format!(
                "{} candidate(s), {} [{}] · {} articles, {} distinct ids, {} dated, {} linked, {} with attachments, {} images · title {:?}",
                found.len(), feed.url, feed.format, parsed.entries.len(), ids.len(), dated, linked, attached, images, parsed.title
            ))
        });
        match line {
            Ok(line) => println!("ok   {name}: {line}"),
            Err(e) if !strict => println!("refused {name}: {e}"),
            Err(e) => {
                println!("FAIL {name}: {e}");
                failed.push(*name);
            }
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}
