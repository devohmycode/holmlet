use super::super::fetch::{Attachment, Entry, Feed};
use super::*;

const DAY: i64 = 86_400;
const NOW: i64 = 1_797_152_400;

fn entry(key: &str, title: &str, published: Option<i64>) -> Entry {
    Entry {
        id: key.into(),
        title: Some(title.into()),
        author: Some("Ada".into()),
        published,
        updated: None,
        link: Some(format!("https://example.com/{key}")),
        summary: None,
        content: Some(format!("<p>{title} <b>body</b></p>")),
        attachments: Vec::new(),
    }
}

fn feed(entries: Vec<Entry>) -> Feed {
    Feed { title: Some("Blog".into()), site: Some("https://example.com/".into()), icon: None, ttl: Some(60), entries }
}

fn count(store: &Store, sql: &str) -> i64 {
    store.db().query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn an_empty_database_gets_the_whole_schema_once() {
    let dir = std::env::temp_dir().join(format!("holmlet-feeds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("feeds.db");
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    assert_eq!(store.version().unwrap(), MIGRATIONS.len() as i64);
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    drop(store);
    let again = Store::open(&path).unwrap();
    assert_eq!(again.version().unwrap(), MIGRATIONS.len() as i64);
    assert_eq!(again.add_feed("https://example.com/feed", NOW).unwrap(), id, "the feed is still there, and not added twice");
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_known_article_is_not_added_twice_and_keeps_its_state() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    let first = feed(vec![entry("a", "First", Some(NOW - DAY)), entry("b", "Second", Some(NOW))]);
    assert_eq!(store.save(id, &first, NOW).unwrap(), Saved { added: 2, changed: 0 });
    let a = store.article(id, "a").unwrap().unwrap();
    store.set_read(a, true).unwrap();
    store.set_starred(a, true).unwrap();
    assert_eq!(store.save(id, &first, NOW + 60).unwrap(), Saved { added: 0, changed: 0 });
    assert_eq!(count(&store, "SELECT count(*) FROM articles"), 2);
    assert_eq!(count(&store, &format!("SELECT read + starred FROM articles WHERE id = {a}")), 2);
    assert_eq!(count(&store, &format!("SELECT seen_at FROM articles WHERE id = {a}")), NOW + 60);
    assert_eq!(count(&store, "SELECT fetched_at FROM feeds"), NOW + 60);
}

#[test]
fn a_changed_article_is_updated_and_its_index_follows() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    store.save(id, &feed(vec![entry("a", "Rust edition", Some(NOW))]), NOW).unwrap();
    let a = store.article(id, "a").unwrap().unwrap();
    store.set_read(a, true).unwrap();
    assert_eq!(store.search("edition", 10).unwrap(), vec![a]);

    let mut changed = entry("a", "Weather report", Some(NOW));
    changed.attachments.push(Attachment { url: "https://example.com/a.mp3".into(), mime: Some("audio/mpeg".into()), length: None });
    assert_eq!(store.save(id, &feed(vec![changed]), NOW + 60).unwrap(), Saved { added: 0, changed: 1 });
    assert_eq!(store.search("edition", 10).unwrap(), Vec::<i64>::new());
    assert_eq!(store.search("weath", 10).unwrap(), vec![a], "the last word matches as a prefix");
    assert_eq!(count(&store, &format!("SELECT read FROM articles WHERE id = {a}")), 1, "a change leaves it read");
    let attachments: String = store.db().query_row("SELECT attachments FROM articles", [], |row| row.get(0)).unwrap();
    assert!(attachments.contains("a.mp3"), "{attachments}");
}

#[test]
fn the_index_reads_text_not_markup() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    let mut e = entry("a", "Title", Some(NOW));
    e.content = Some(r#"<p class="lead">Caf&eacute; &amp; cr&egrave;me</p><script>var hidden = 1;</script><a href="https://x">link</a>"#.into());
    store.save(id, &feed(vec![e]), NOW).unwrap();
    assert!(store.search("lead", 10).unwrap().is_empty(), "attributes are not indexed");
    assert!(store.search("hidden", 10).unwrap().is_empty(), "scripts are not indexed");
    assert_eq!(store.search("link", 10).unwrap().len(), 1);
    assert_eq!(store.search("\"quoted", 10).unwrap(), Vec::<i64>::new(), "a stray quote is not a syntax error");
    assert_eq!(plain_text("<p>a&nbsp;&lt;b&gt;</p>  <style>p{}</style>c"), "a <b> c");
}

#[test]
fn the_purge_takes_old_and_surplus_articles_the_feed_dropped_but_spares_starred_ones() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    let old = |k: &str| entry(k, k, Some(NOW - 90 * DAY));
    store.save(id, &feed(vec![old("old"), old("starred"), old("listed"), entry("new", "new", Some(NOW - DAY))]), NOW - DAY).unwrap();
    store.set_starred(store.article(id, "starred").unwrap().unwrap(), true).unwrap();
    // The next fetch no longer lists "old" and "starred"; "listed" is still in the feed.
    store.save(id, &feed(vec![old("listed"), entry("new", "new", Some(NOW - DAY))]), NOW).unwrap();
    assert_eq!(store.purge(NOW, Keep::default()).unwrap(), 1);
    assert_eq!(store.article(id, "old").unwrap(), None);
    assert!(store.article(id, "starred").unwrap().is_some());
    assert!(store.article(id, "listed").unwrap().is_some(), "an article still in the feed stays, or it would come back as new");

    // Past the newest kept per feed: the oldest dropped one goes, even when recent.
    let recent: Vec<Entry> = (0..5).map(|i| entry(&format!("r{i}"), "r", Some(NOW - i * 60))).collect();
    store.save(id, &feed(recent), NOW).unwrap();
    store.save(id, &feed(Vec::new()), NOW + 60).unwrap();
    store.purge(NOW + 60, Keep { days: 60, per_feed: 3 }).unwrap();
    assert!(store.article(id, "r0").unwrap().is_some());
    assert!(store.article(id, "r4").unwrap().is_none());
    assert!(store.article(id, "starred").unwrap().is_some());
}

#[test]
fn removing_a_feed_removes_its_articles_and_their_index() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    store.save(id, &feed(vec![entry("a", "Gone soon", Some(NOW))]), NOW).unwrap();
    store.remove_feed(id).unwrap();
    assert_eq!(count(&store, "SELECT count(*) FROM articles"), 0);
    assert!(store.search("gone", 10).unwrap().is_empty());
}

#[test]
fn a_first_version_database_moves_to_the_last_keeping_its_feeds() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(MIGRATIONS[0]).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute("INSERT INTO feeds (address, added_at, fetched_at) VALUES ('https://example.com/feed', 1, 500)", []).unwrap();
    migrate(&mut db).unwrap();
    let store = Store { db };
    assert_eq!(store.version().unwrap(), MIGRATIONS.len() as i64);
    let timing = store.timings().unwrap().pop().unwrap();
    assert_eq!(timing.tried_at, Some(500), "the last fetch counts as the last try");
}

#[test]
fn an_error_counts_a_failure_and_a_success_clears_it() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    let report = store.record(id, Err("offline".into()), NOW).unwrap();
    assert_eq!(report.error.as_deref(), Some("offline"));
    store.record(id, Err("offline".into()), NOW + 60).unwrap();
    assert_eq!(store.timings().unwrap()[0].failures, 2);
    assert_eq!(count(&store, "SELECT count(*) FROM feeds WHERE fetched_at IS NULL"), 1, "a failure is not a fetch");
    let fetch = Fetch { outcome: Outcome::NotModified, moved_to: None, validators: Validators::default(), max_age: Some(900) };
    store.record(id, Ok(fetch), NOW + 120).unwrap();
    let t = store.timings().unwrap().pop().unwrap();
    assert_eq!((t.failures, t.tried_at, t.max_age), (0, Some(NOW + 120), Some(900)));
}

#[test]
fn pages_of_articles_follow_each_other_without_repeat_and_filter() {
    let mut store = Store::memory().unwrap();
    let a = store.add_feed("https://a.example/feed", NOW).unwrap();
    let b = store.add_feed("https://b.example/feed", NOW).unwrap();
    store.save(a, &feed((0..30).map(|i| entry(&format!("a{i}"), "A", Some(NOW - i * 60))).collect()), NOW).unwrap();
    // Two articles of b share a date, so the cursor's id breaks the tie.
    store.save(b, &feed((0..10).map(|i| entry(&format!("b{i}"), "B", Some(NOW - (i / 2) * 90))).collect()), NOW).unwrap();

    let mut seen = Vec::new();
    let mut query = ArticleQuery { limit: 7, ..Default::default() };
    loop {
        let page = store.articles(&query).unwrap();
        let Some(last) = page.last() else { break };
        query.before = Some(Cursor { at: last.at, id: last.id });
        seen.extend(page.into_iter().map(|r| (r.at, r.id)));
    }
    assert_eq!(seen.len(), 40);
    let mut sorted = seen.clone();
    sorted.sort_by(|x, y| y.cmp(x));
    sorted.dedup();
    assert_eq!(sorted, seen, "newest first, each once");

    let only_b = store.articles(&ArticleQuery { feed: Some(b), limit: 100, ..Default::default() }).unwrap();
    assert_eq!(only_b.len(), 10);
    assert_eq!(only_b[0].preview, "B body");
    let first = store.article(a, "a0").unwrap().unwrap();
    store.mark(&[first], true).unwrap();
    store.set_starred(first, true).unwrap();
    assert_eq!(store.articles(&ArticleQuery { unread: true, limit: 100, ..Default::default() }).unwrap().len(), 39);
    assert_eq!(store.articles(&ArticleQuery { starred: true, limit: 100, ..Default::default() }).unwrap()[0].id, first);
}

#[test]
fn feeds_count_their_unread_and_mark_all_spares_what_came_later() {
    let mut store = Store::memory().unwrap();
    let a = store.add_feed("https://a.example/feed", NOW).unwrap();
    store.save(a, &feed(vec![entry("1", "One", Some(NOW)), entry("2", "Two", Some(NOW))]), NOW).unwrap();
    store.save(a, &feed(vec![entry("1", "One", Some(NOW)), entry("2", "Two", Some(NOW)), entry("3", "Three", Some(NOW))]), NOW + 60).unwrap();
    assert_eq!(store.feeds().unwrap()[0].unread, 3);
    assert_eq!(store.feeds().unwrap()[0].title.as_deref(), Some("Blog"));
    assert_eq!(store.mark_all(Some(a), None, NOW).unwrap(), 2, "the article first seen after the page was shown stays unread");
    assert_eq!(store.feeds().unwrap()[0].unread, 1);
    assert_eq!(store.link(store.article(a, "3").unwrap().unwrap()).unwrap().as_deref(), Some("https://example.com/3"));
}

#[test]
fn the_settings_rename_move_space_out_and_resume_a_feed() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://example.com/feed", NOW).unwrap();
    store.save(id, &feed(vec![entry("1", "One", Some(NOW))]), NOW).unwrap();
    let news = store.add_folder(" News ").unwrap();
    assert_eq!(store.add_folder("News").unwrap(), news, "a folder of that name already exists");
    store.edit_feed(id, &Edit::Name(Some("  Mine ".into()))).unwrap();
    store.edit_feed(id, &Edit::Folder(Some(news))).unwrap();
    store.edit_feed(id, &Edit::Interval(Some(120))).unwrap();
    store.edit_feed(id, &Edit::Images(true)).unwrap();
    let row = store.feeds().unwrap().pop().unwrap();
    assert_eq!((row.title.as_deref(), row.name.as_deref(), row.folder, row.interval, row.images), (Some("Mine"), Some("Mine"), Some(news), Some(120), true));
    store.edit_feed(id, &Edit::Name(Some(" ".into()))).unwrap();
    assert_eq!(store.feeds().unwrap()[0].title.as_deref(), Some("Blog"), "an empty name gives the feed's own title back");

    store.record(id, Err("offline".into()), NOW).unwrap();
    store.record(id, Ok(Fetch { outcome: Outcome::Gone, moved_to: None, validators: Validators::default(), max_age: None }), NOW).unwrap();
    store.edit_feed(id, &Edit::Resume).unwrap();
    let t = store.timings().unwrap().pop().unwrap();
    assert!(!t.suspended && t.failures == 0 && t.tried_at.is_none(), "resumed and due at once");

    store.rename_folder(news, "World").unwrap();
    assert_eq!(store.folders().unwrap()[0].name, "World");
    store.remove_folder(news).unwrap();
    assert_eq!(store.feeds().unwrap()[0].folder, None, "its feeds stay, out of any folder");
}

#[test]
fn notices_skip_the_initial_snapshot_and_group_only_new_rows_per_fetch() {
    let mut store = Store::memory().unwrap();
    let id = store.add_feed("https://a.example/feed", NOW).unwrap();
    assert!(!store.feeds().unwrap()[0].notices);
    store.edit_feed(id, &Edit::Notices(true)).unwrap();
    assert!(store.feeds().unwrap()[0].notices);
    let fetch = |entries| Ok(Fetch {
        outcome: Outcome::Fetched(feed(entries)),
        moved_to: None,
        validators: Validators::default(),
        max_age: None,
    });
    store.record(id, Err("offline".into()), NOW).unwrap();
    let unchanged = Fetch { outcome: Outcome::NotModified, moved_to: None, validators: Validators::default(), max_age: None };
    store.record(id, Ok(unchanged), NOW).unwrap();
    let snapshot = (0..50).map(|i| entry(&i.to_string(), "News", None)).collect();
    let initial = store.record(id, fetch(snapshot), NOW + 1).unwrap();
    assert_eq!(initial.added, 50);
    assert!(initial.arrivals.is_empty());
    let batch = || vec![entry("0", "Revised", None), entry("b", "Second", Some(NOW)), entry("c", "Latest", None)];
    let report = store.record(id, fetch(batch()), NOW + 2).unwrap();
    assert_eq!((report.added, report.changed, report.arrivals.len()), (2, 1, 2));
    assert_eq!(report.arrivals[1].id, store.article(id, "c").unwrap().unwrap());
    assert_eq!(report.arrivals[1].at, NOW + 2);
    assert_eq!(report.arrivals[0].at, NOW);
    assert!(store.record(id, fetch(batch()), NOW + 3).unwrap().arrivals.is_empty());

    let address = "https://b.example/rss";
    let outline = super::super::opml::Outline { address: address.into(), title: None, folder: None };
    store.import_opml(&[outline], NOW).unwrap();
    let imported = store.feeds().unwrap().into_iter().find(|f| f.address == address).unwrap();
    assert!(store.record(imported.id, fetch(batch()), NOW).unwrap().arrivals.is_empty());
}
