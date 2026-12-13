//! The feed reader: RSS (0.9x, 1.0 and 2.0), Atom 1.0 and JSON Feed 1.1 feeds the user follows, fetched in the background, kept
//! in a local SQLite database with a full-text index, and read in the notch as cleaned HTML.
//!
//! Its three crates: `feed-rs` reads every format, `rusqlite` (SQLite built in, FTS5 included) keeps the articles, `ammonia`
//! cleans their HTML. Feeds are fetched with the app's `reqwest`, OPML is read and written with its `quick-xml`.

pub mod commands;
pub mod fetch;
pub mod schedule;
pub mod store;
pub mod worker;

#[cfg(test)]
mod test_server;

#[cfg(test)]
mod tests {
    #[test]
    fn every_format_reads() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Blog</title><link>https://example.com/</link>
            <item><title>First</title><link>https://example.com/1</link><guid>a-1</guid></item></channel></rss>"#;
        let atom = r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title>Site</title><id>urn:site</id>
            <updated>2026-12-13T09:00:00Z</updated><entry><title>Second</title><id>urn:2</id><updated>2026-12-13T09:00:00Z</updated>
            <link href="https://example.com/2"/></entry></feed>"#;
        let json = r#"{"version":"https://jsonfeed.org/version/1.1","title":"Notes",
            "items":[{"id":"3","title":"Third","url":"https://example.com/3"}]}"#;
        for (source, title) in [(rss, "First"), (atom, "Second"), (json, "Third")] {
            let feed = feed_rs::parser::parse(source.as_bytes()).expect("the feed reads");
            assert_eq!(feed.entries.len(), 1);
            assert_eq!(feed.entries[0].title.as_ref().map(|t| t.content.as_str()), Some(title));
        }
    }

    #[test]
    fn the_database_finds_words() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE VIRTUAL TABLE articles USING fts5(title, content);
             INSERT INTO articles VALUES ('Rust 2027', 'The edition is out'), ('Weather', 'Rain all week');",
        )
        .unwrap();
        let found: String = db.query_row("SELECT title FROM articles WHERE articles MATCH 'edition'", [], |row| row.get(0)).unwrap();
        assert_eq!(found, "Rust 2027");
    }

    #[test]
    fn cleaned_html_runs_nothing() {
        let html = r#"<p onclick="steal()">Hi <a href="javascript:steal()">link</a><img src="x.png" onerror="steal()"></p><script>steal()</script>"#;
        let clean = ammonia::clean(html);
        assert!(!clean.contains("steal"), "{clean}");
        assert!(clean.contains("<p>Hi"), "{clean}");
    }
}
