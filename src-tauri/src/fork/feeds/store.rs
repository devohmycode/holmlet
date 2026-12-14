//! The feed reader's local database (SQLite, in the app's data folder): folders, feeds with what their last fetch left, and articles
//! with a full-text index over their title, author and text.
//!
//! The schema carries its version (`PRAGMA user_version`); `open` applies the migrations it lacks, in one transaction each.
//!
//! Saving a fetch adds the articles not seen before and updates the ones whose text changed, leaving read and starred as they were.
//! Every article present in a fetch is marked seen at that time. The purge only takes articles the feed no longer lists (seen before
//! its last fetch), so one still in the feed never comes back as new; of those, it takes the ones older than the days kept, or past
//! the newest kept for their feed, and never a starred one.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use super::fetch::{Feed, Fetch, Outcome, Validators};
use super::schedule::Timing;

/// Each migration takes the schema from its index to the next version.
const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE folders (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    position INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE feeds (
    id INTEGER PRIMARY KEY,
    address TEXT NOT NULL UNIQUE,
    -- The feed's own title, site and icon, from its last fetch; name is the user's, when renamed.
    title TEXT,
    name TEXT,
    site TEXT,
    icon TEXT,
    folder INTEGER REFERENCES folders(id) ON DELETE SET NULL,
    position INTEGER NOT NULL DEFAULT 0,
    -- Minutes between fetches chosen for this feed; NULL takes the default.
    interval INTEGER,
    -- The feed's remote images are shown without asking.
    images INTEGER NOT NULL DEFAULT 0,
    etag TEXT,
    modified TEXT,
    -- What the feed and the site ask: minutes (ttl) and seconds (Cache-Control's max-age).
    ttl INTEGER,
    max_age INTEGER,
    added_at INTEGER NOT NULL,
    fetched_at INTEGER,
    error TEXT,
    failures INTEGER NOT NULL DEFAULT 0,
    suspended INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE articles (
    id INTEGER PRIMARY KEY,
    feed INTEGER NOT NULL REFERENCES feeds(id) ON DELETE CASCADE,
    -- The article's identifier in its feed.
    key TEXT NOT NULL,
    title TEXT,
    author TEXT,
    published INTEGER,
    updated INTEGER,
    link TEXT,
    summary TEXT,
    content TEXT,
    -- JSON: [{url, mime, length}].
    attachments TEXT NOT NULL DEFAULT '[]',
    -- The plain text of its content or summary, for the index.
    text TEXT NOT NULL DEFAULT '',
    first_seen INTEGER NOT NULL,
    seen_at INTEGER NOT NULL,
    read INTEGER NOT NULL DEFAULT 0,
    starred INTEGER NOT NULL DEFAULT 0,
    UNIQUE (feed, key)
);
CREATE INDEX articles_by_date ON articles (feed, coalesce(published, first_seen));
CREATE INDEX articles_unread ON articles (read, feed);
CREATE VIRTUAL TABLE articles_text USING fts5 (
    title, author, text, content = 'articles', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER articles_text_add AFTER INSERT ON articles BEGIN
    INSERT INTO articles_text (rowid, title, author, text) VALUES (new.id, new.title, new.author, new.text);
END;
CREATE TRIGGER articles_text_remove AFTER DELETE ON articles BEGIN
    INSERT INTO articles_text (articles_text, rowid, title, author, text) VALUES ('delete', old.id, old.title, old.author, old.text);
END;
CREATE TRIGGER articles_text_change AFTER UPDATE OF title, author, text ON articles BEGIN
    INSERT INTO articles_text (articles_text, rowid, title, author, text) VALUES ('delete', old.id, old.title, old.author, old.text);
    INSERT INTO articles_text (rowid, title, author, text) VALUES (new.id, new.title, new.author, new.text);
END;
"#,
// The last try, failed or not, which the schedule counts from; fetched_at stays the last fetch that read the feed.
r#"
ALTER TABLE feeds ADD COLUMN tried_at INTEGER;
UPDATE feeds SET tried_at = fetched_at;
"#,
r#"
ALTER TABLE feeds ADD COLUMN notices INTEGER NOT NULL DEFAULT 0;
"#];

/// A feed as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedRow {
    pub id: i64,
    pub address: String,
    /// The user's name for it, else the feed's own title.
    pub title: Option<String>,
    pub site: Option<String>,
    pub icon: Option<String>,
    pub folder: Option<i64>,
    pub error: Option<String>,
    pub suspended: bool,
    pub unread: i64,
    /// The user's name for it, when renamed.
    pub name: Option<String>,
    /// Minutes between fetches chosen for it; None takes the default.
    pub interval: Option<i64>,
    /// Its remote images are shown without asking.
    pub images: bool,
    pub notices: bool,
    /// The last fetch that read it, seconds since 1970.
    pub fetched_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FolderRow {
    pub id: i64,
    pub name: String,
}

/// Where a page of articles starts: after the article at `at` with id `id`, in newest-first order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Cursor {
    pub at: i64,
    pub id: i64,
}

/// Which articles a page lists: one feed's, one folder's or all; only unread or only starred ones.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArticleQuery {
    pub feed: Option<i64>,
    pub folder: Option<i64>,
    pub unread: bool,
    pub starred: bool,
    pub before: Option<Cursor>,
    pub limit: usize,
}

/// An article as the list shows it: no content, the start of its text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleRow {
    pub id: i64,
    pub feed: i64,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Its date, or when it was first seen when it has none: seconds since 1970.
    pub at: i64,
    pub link: Option<String>,
    pub preview: String,
    pub read: bool,
    pub starred: bool,
}

/// One change to a feed's settings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Edit {
    Name(Option<String>),
    Folder(Option<i64>),
    Interval(Option<i64>),
    Images(bool),
    Notices(bool),
    Resume,
}

/// What a fetch left for one feed, as the page is told.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub feed: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub arrivals: Vec<Arrival>,
    pub added: usize,
    pub changed: usize,
    /// The fetch's error, or `gone` for a feed suspended because the site says it no longer exists.
    pub error: Option<String>,
}

/// Only newly inserted rows after the initial snapshot. Never send article bodies to the windows.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Arrival {
    pub id: i64,
    pub at: i64,
    pub title: Option<String>,
    pub linked: bool,
}

/// What the purge keeps.
#[derive(Debug, Clone, Copy)]
pub struct Keep {
    pub days: i64,
    pub per_feed: i64,
}

impl Default for Keep {
    fn default() -> Self {
        Keep { days: 60, per_feed: 500 }
    }
}

/// What saving a fetch changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub added: usize,
    pub changed: usize,
}

pub struct Store {
    db: Connection,
}

impl Store {
    /// Opens the database at `path`, creating it, and brings its schema up to date.
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        let db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        Store::ready(db)
    }

    /// A database in memory, for tests.
    pub fn memory() -> rusqlite::Result<Store> {
        Store::ready(Connection::open_in_memory()?)
    }

    fn ready(mut db: Connection) -> rusqlite::Result<Store> {
        db.pragma_update(None, "foreign_keys", true)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut db)?;
        Ok(Store { db })
    }

    pub fn version(&self) -> rusqlite::Result<i64> {
        self.db.pragma_query_value(None, "user_version", |row| row.get(0))
    }

    /// Adds a feed by its address, or gives the one already there.
    pub fn add_feed(&self, address: &str, now: i64) -> rusqlite::Result<i64> {
        self.db.execute("INSERT INTO feeds (address, added_at) VALUES (?1, ?2) ON CONFLICT (address) DO NOTHING", params![address, now])?;
        self.db.query_row("SELECT id FROM feeds WHERE address = ?1", [address], |row| row.get(0))
    }

    /// Removes a feed with its articles.
    pub fn remove_feed(&self, feed: i64) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM feeds WHERE id = ?1", [feed]).map(|_| ())
    }

    /// What the schedule needs of every feed.
    pub fn timings(&self) -> rusqlite::Result<Vec<Timing>> {
        let mut rows = self.db.prepare_cached("SELECT id, interval, ttl, max_age, tried_at, failures, suspended FROM feeds")?;
        let timings = rows
            .query_map([], |r| {
                Ok(Timing {
                    feed: r.get(0)?,
                    interval: r.get(1)?,
                    ttl: r.get(2)?,
                    max_age: r.get(3)?,
                    tried_at: r.get(4)?,
                    failures: r.get(5)?,
                    suspended: r.get(6)?,
                })
            })?
            .collect();
        timings
    }

    /// What a fetch of the feed sends: its address and what its last copy came with.
    pub fn request(&self, feed: i64) -> rusqlite::Result<Option<(String, Validators)>> {
        self.db
            .query_row("SELECT address, etag, modified FROM feeds WHERE id = ?1", [feed], |r| {
                Ok((r.get(0)?, Validators { etag: r.get(1)?, modified: r.get(2)? }))
            })
            .optional()
    }

    /// Keeps the result of a fetch of the feed, tried at `now`: its articles and what to send next time, or its error. A feed
    /// moved for good takes its new address, unless another feed already has it; a feed gone for good is suspended.
    pub fn record(&mut self, feed: i64, result: Result<Fetch, String>, now: i64) -> rusqlite::Result<Report> {
        let mut report = Report { feed, ..Report::default() };
        let fetch = match result {
            Ok(fetch) => fetch,
            Err(error) => {
                self.db.execute("UPDATE feeds SET tried_at = ?2, error = ?3, failures = failures + 1 WHERE id = ?1", params![feed, now, error])?;
                report.error = Some(error);
                return Ok(report);
            }
        };
        if let Some(address) = &fetch.moved_to {
            self.db.execute("UPDATE OR IGNORE feeds SET address = ?2 WHERE id = ?1", params![feed, address])?;
        }
        match &fetch.outcome {
            Outcome::Gone => {
                self.db.execute("UPDATE feeds SET tried_at = ?2, error = 'gone', suspended = 1 WHERE id = ?1", params![feed, now])?;
                report.error = Some("gone".into());
                return Ok(report);
            }
            Outcome::NotModified => {
                self.db.execute("UPDATE feeds SET fetched_at = ?2 WHERE id = ?1 AND fetched_at IS NOT NULL", params![feed, now])?;
            }
            Outcome::Fetched(fetched) => {
                let saved = self.save_into(feed, fetched, now, &mut report.arrivals)?;
                (report.added, report.changed) = (saved.added, saved.changed);
            }
        }
        self.db.execute(
            "UPDATE feeds SET tried_at = ?2, etag = ?3, modified = ?4, max_age = ?5, error = NULL, failures = 0, suspended = 0
             WHERE id = ?1",
            params![feed, now, fetch.validators.etag, fetch.validators.modified, fetch.max_age.map(|s| s as i64)],
        )?;
        Ok(report)
    }

    /// Keeps what a fetch brought: the feed's title, site, icon and ttl, and its articles.
    pub fn save(&mut self, feed: i64, fetched: &Feed, now: i64) -> rusqlite::Result<Saved> {
        self.save_into(feed, fetched, now, &mut Vec::new())
    }

    fn save_into(&mut self, feed: i64, fetched: &Feed, now: i64, arrivals: &mut Vec<Arrival>) -> rusqlite::Result<Saved> {
        let tx = self.db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // A subscription or OPML import has no successful fetch yet, even after retries.
        let initialized = tx.query_row("SELECT fetched_at IS NOT NULL FROM feeds WHERE id = ?1", [feed], |r| r.get::<_, bool>(0))?;
        tx.execute(
            "UPDATE feeds SET title = coalesce(?2, title), site = coalesce(?3, site), icon = coalesce(?4, icon), ttl = ?5,
                 fetched_at = ?6 WHERE id = ?1",
            params![feed, fetched.title, fetched.site, fetched.icon, fetched.ttl, now],
        )?;
        let mut saved = Saved::default();
        {
            let mut add = tx.prepare_cached(
                "INSERT INTO articles (feed, key, title, author, published, updated, link, summary, content, attachments, text,
                     first_seen, seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)
                 ON CONFLICT (feed, key) DO NOTHING",
            )?;
            let mut change = tx.prepare_cached(
                "UPDATE articles SET title = ?3, author = ?4, published = ?5, updated = ?6, link = ?7, summary = ?8, content = ?9,
                     attachments = ?10, text = ?11
                 WHERE feed = ?1 AND key = ?2 AND (title IS NOT ?3 OR author IS NOT ?4 OR published IS NOT ?5 OR updated IS NOT ?6
                     OR link IS NOT ?7 OR summary IS NOT ?8 OR content IS NOT ?9 OR attachments IS NOT ?10)",
            )?;
            let mut seen = tx.prepare_cached("UPDATE articles SET seen_at = ?3 WHERE feed = ?1 AND key = ?2")?;
            for e in &fetched.entries {
                let attachments = serde_json::to_string(&e.attachments).unwrap_or_else(|_| "[]".into());
                let text = plain_text(e.content.as_deref().or(e.summary.as_deref()).unwrap_or(""));
                let values = params![feed, e.id, e.title, e.author, e.published, e.updated, e.link, e.summary, e.content, attachments, text];
                if add.execute(params![feed, e.id, e.title, e.author, e.published, e.updated, e.link, e.summary, e.content, attachments, text, now])? == 1 {
                    saved.added += 1;
                    if initialized {
                        arrivals.push(Arrival {
                            id: tx.last_insert_rowid(),
                            at: e.published.unwrap_or(now),
                            title: e.title.clone(),
                            linked: e.link.is_some(),
                        });
                    }
                    continue;
                }
                if change.execute(values)? == 1 {
                    saved.changed += 1;
                }
                seen.execute(params![feed, e.id, now])?;
            }
        }
        tx.commit()?;
        Ok(saved)
    }

    /// Takes out the articles their feed no longer lists that are older than `keep.days`, or past the `keep.per_feed` newest of their
    /// feed; never a starred one. Gives how many went.
    pub fn purge(&self, now: i64, keep: Keep) -> rusqlite::Result<usize> {
        self.db.execute(
            "DELETE FROM articles WHERE id IN (
                 SELECT a.id FROM (
                     SELECT id, feed, starred, seen_at, coalesce(published, first_seen) AS at,
                         row_number() OVER (PARTITION BY feed ORDER BY coalesce(published, first_seen) DESC, id DESC) AS rank
                     FROM articles
                 ) a JOIN feeds f ON f.id = a.feed
                 WHERE a.starred = 0 AND a.seen_at < f.fetched_at AND (a.at < ?1 OR a.rank > ?2)
             )",
            params![now - keep.days * 86_400, keep.per_feed],
        )
    }

    pub fn set_read(&self, article: i64, read: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE articles SET read = ?2 WHERE id = ?1", params![article, read]).map(|_| ())
    }

    pub fn set_starred(&self, article: i64, starred: bool) -> rusqlite::Result<()> {
        self.db.execute("UPDATE articles SET starred = ?2 WHERE id = ?1", params![article, starred]).map(|_| ())
    }

    /// The articles whose title, author or text hold every word of `words`, newest first (word prefixes match the last word).
    pub fn search(&self, words: &str, limit: usize) -> rusqlite::Result<Vec<i64>> {
        let Some(query) = fts_query(words) else { return Ok(Vec::new()) };
        let mut found = self.db.prepare_cached(
            "SELECT a.id FROM articles_text t JOIN articles a ON a.id = t.rowid WHERE articles_text MATCH ?1
             ORDER BY coalesce(a.published, a.first_seen) DESC LIMIT ?2",
        )?;
        let ids = found.query_map(params![query, limit as i64], |row| row.get(0))?.collect();
        ids
    }

    /// The article's row id, by its feed and its identifier there.
    pub fn article(&self, feed: i64, key: &str) -> rusqlite::Result<Option<i64>> {
        self.db.query_row("SELECT id FROM articles WHERE feed = ?1 AND key = ?2", params![feed, key], |row| row.get(0)).optional()
    }

    /// Every feed, in its folder's order then its own, with how many of its articles are unread.
    pub fn feeds(&self) -> rusqlite::Result<Vec<FeedRow>> {
        let mut rows = self.db.prepare_cached(
            "SELECT f.id, f.address, coalesce(f.name, f.title), f.site, f.icon, f.folder, f.error, f.suspended,
                 (SELECT count(*) FROM articles a WHERE a.feed = f.id AND a.read = 0), f.name, f.interval, f.images, f.fetched_at, f.notices
             FROM feeds f LEFT JOIN folders d ON d.id = f.folder
             ORDER BY d.position, d.name, f.position, coalesce(f.name, f.title, f.address) COLLATE NOCASE",
        )?;
        let feeds = rows
            .query_map([], |r| {
                Ok(FeedRow {
                    id: r.get(0)?,
                    address: r.get(1)?,
                    title: r.get(2)?,
                    site: r.get(3)?,
                    icon: r.get(4)?,
                    folder: r.get(5)?,
                    error: r.get(6)?,
                    suspended: r.get(7)?,
                    unread: r.get(8)?,
                    name: r.get(9)?,
                    interval: r.get(10)?,
                    images: r.get(11)?,
                    fetched_at: r.get(12)?,
                    notices: r.get(13)?,
                })
            })?
            .collect();
        feeds
    }

    pub fn folders(&self) -> rusqlite::Result<Vec<FolderRow>> {
        let mut rows = self.db.prepare_cached("SELECT id, name FROM folders ORDER BY position, name COLLATE NOCASE")?;
        let folders = rows.query_map([], |r| Ok(FolderRow { id: r.get(0)?, name: r.get(1)? }))?.collect();
        folders
    }

    /// One page of articles, newest first: those after `query.before` in that order, so a page never repeats or skips one when
    /// articles arrive in between.
    pub fn articles(&self, query: &ArticleQuery) -> rusqlite::Result<Vec<ArticleRow>> {
        let (at, id) = query.before.map_or((i64::MAX, i64::MAX), |c| (c.at, c.id));
        let mut rows = self.db.prepare_cached(
            "SELECT a.id, a.feed, a.title, a.author, coalesce(a.published, a.first_seen) AS at, a.link, substr(a.text, 1, 240),
                 a.read, a.starred
             FROM articles a JOIN feeds f ON f.id = a.feed
             WHERE (?1 IS NULL OR a.feed = ?1) AND (?2 IS NULL OR f.folder = ?2) AND (?3 = 0 OR a.read = 0) AND (?4 = 0 OR a.starred = 1)
                 AND (at < ?5 OR (at = ?5 AND a.id < ?6))
             ORDER BY at DESC, a.id DESC LIMIT ?7",
        )?;
        let limit = query.limit.clamp(1, 500) as i64;
        let params = params![query.feed, query.folder, query.unread, query.starred, at, id, limit];
        let articles = rows
            .query_map(params, |r| {
                Ok(ArticleRow {
                    id: r.get(0)?,
                    feed: r.get(1)?,
                    title: r.get(2)?,
                    author: r.get(3)?,
                    at: r.get(4)?,
                    link: r.get(5)?,
                    preview: r.get(6)?,
                    read: r.get(7)?,
                    starred: r.get(8)?,
                })
            })?
            .collect();
        articles
    }

    /// Marks the articles read or unread.
    pub fn mark(&mut self, articles: &[i64], read: bool) -> rusqlite::Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut mark = tx.prepare_cached("UPDATE articles SET read = ?2 WHERE id = ?1")?;
            for id in articles {
                mark.execute(params![id, read])?;
            }
        }
        tx.commit()
    }

    /// Marks read every article of the feed, the folder or all feeds that arrived by `until` (seconds, first seen): one that
    /// arrives while the user decides stays unread. Gives how many changed.
    pub fn mark_all(&self, feed: Option<i64>, folder: Option<i64>, until: i64) -> rusqlite::Result<usize> {
        self.db.execute(
            "UPDATE articles SET read = 1 WHERE read = 0 AND first_seen <= ?3 AND (?1 IS NULL OR feed = ?1)
                 AND (?2 IS NULL OR feed IN (SELECT id FROM feeds WHERE folder = ?2))",
            params![feed, folder, until],
        )
    }

    /// The article's link, to open it in the browser.
    pub fn link(&self, article: i64) -> rusqlite::Result<Option<String>> {
        self.db.query_row("SELECT link FROM articles WHERE id = ?1", [article], |row| row.get(0)).optional().map(Option::flatten)
    }

    /// Changes one setting of a feed. A name or an interval set to None goes back to the feed's own title, or the default.
    pub fn edit_feed(&self, feed: i64, edit: &Edit) -> rusqlite::Result<()> {
        match edit {
            Edit::Name(name) => {
                let name = name.as_deref().map(str::trim).filter(|n| !n.is_empty());
                self.db.execute("UPDATE feeds SET name = ?2 WHERE id = ?1", params![feed, name])
            }
            Edit::Folder(folder) => self.db.execute("UPDATE feeds SET folder = ?2 WHERE id = ?1", params![feed, folder]),
            Edit::Interval(minutes) => self.db.execute("UPDATE feeds SET interval = ?2 WHERE id = ?1", params![feed, minutes]),
            Edit::Notices(on) => self.db.execute("UPDATE feeds SET notices = ?2 WHERE id = ?1", params![feed, on]),
            Edit::Images(images) => self.db.execute("UPDATE feeds SET images = ?2 WHERE id = ?1", params![feed, images]),
            // Back on the schedule: due at once, its failures forgotten.
            Edit::Resume => self.db.execute("UPDATE feeds SET suspended = 0, failures = 0, tried_at = NULL WHERE id = ?1", [feed]),
        }
        .map(|_| ())
    }

    /// Adds a folder at the end, or gives the one already named so.
    pub fn add_folder(&self, name: &str) -> rusqlite::Result<i64> {
        let name = name.trim();
        if let Some(id) = self.db.query_row("SELECT id FROM folders WHERE name = ?1", [name], |r| r.get(0)).optional()? {
            return Ok(id);
        }
        self.db.execute("INSERT INTO folders (name, position) VALUES (?1, (SELECT coalesce(max(position), 0) + 1 FROM folders))", [name])?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_folder(&self, folder: i64, name: &str) -> rusqlite::Result<()> {
        self.db.execute("UPDATE folders SET name = ?2 WHERE id = ?1", params![folder, name.trim()]).map(|_| ())
    }

    /// Removes a folder; its feeds stay, out of any folder.
    pub fn remove_folder(&self, folder: i64) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM folders WHERE id = ?1", [folder]).map(|_| ())
    }

    #[cfg(test)]
    fn db(&self) -> &Connection {
        &self.db
    }
}

fn migrate(db: &mut Connection) -> rusqlite::Result<()> {
    let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (at, migration) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = db.transaction()?;
        tx.execute_batch(migration)?;
        tx.pragma_update(None, "user_version", at as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

/// The user's words as an FTS5 query: each one quoted, so none is read as an operator; the last one also matches as a prefix.
fn fts_query(words: &str) -> Option<String> {
    let words: Vec<String> = words.split_whitespace().map(|w| format!("\"{}\"", w.replace('"', "\"\""))).collect();
    let last = words.last()?.clone();
    let mut query = words[..words.len() - 1].join(" ");
    if !query.is_empty() {
        query.push(' ');
    }
    query.push_str(&last);
    query.push('*');
    Some(query)
}

/// The text of some HTML, for the index: tags out, the contents of scripts and styles out, the common entities read, spaces folded.
pub(super) fn plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        text.push(' ');
        let tag = &rest[open..];
        let lower = tag.get(..8).unwrap_or(tag).to_ascii_lowercase();
        let skip_to = if lower.starts_with("<script") { Some("</script") } else if lower.starts_with("<style") { Some("</style") } else { None };
        rest = match skip_to {
            Some(end) => match tag.to_ascii_lowercase().find(end) {
                Some(at) => tag[at..].find('>').map_or("", |close| &tag[at + close + 1..]),
                None => "",
            },
            None => tag.find('>').map_or("", |close| &tag[close + 1..]),
        };
    }
    text.push_str(rest);
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;

impl Store {
    /// Import once per address, without moving or renaming subscriptions already in the database.
    pub fn import_opml(&mut self, feeds: &[super::opml::Outline], now: i64) -> rusqlite::Result<usize> {
        let tx = self.db.transaction()?;
        let mut added = 0;
        for feed in feeds {
            let Some(id) = tx.query_row(
                "INSERT INTO feeds (address, name, added_at) VALUES (?1, ?2, ?3) ON CONFLICT(address) DO NOTHING RETURNING id",
                params![feed.address, feed.title, now],
                |row| row.get::<_, i64>(0),
            ).optional()? else { continue };
            if let Some(name) = &feed.folder {
                let folder = Self::find_or_add_folder(&tx, name)?;
                tx.execute("UPDATE feeds SET folder = ?1 WHERE id = ?2", params![folder, id])?;
            }
            added += 1;
        }
        tx.commit()?;
        Ok(added)
    }

    fn find_or_add_folder(db: &Connection, name: &str) -> rusqlite::Result<i64> {
        if let Some(id) = db.query_row("SELECT id FROM folders WHERE name = ?1 ORDER BY id LIMIT 1", [name], |row| row.get(0)).optional()? {
            return Ok(id);
        }
        db.execute("INSERT INTO folders (name) VALUES (?1)", [name])?;
        Ok(db.last_insert_rowid())
    }

    pub fn export_opml(&self) -> rusqlite::Result<Vec<super::opml::Outline>> {
        let mut stmt = self.db.prepare(
            "SELECT f.address, coalesce(f.name, f.title), d.name FROM feeds f LEFT JOIN folders d ON d.id = f.folder
             ORDER BY d.position, d.id, f.position, f.id",
        )?;
        let rows = stmt.query_map([], |row| Ok(super::opml::Outline { address: row.get(0)?, title: row.get(1)?, folder: row.get(2)? }))?;
        rows.collect()
    }
}

impl Store {
    /// Read the body only on demand. Fetching an image later must not undo a mark as unread.
    pub(super) fn read_article(&self, article: i64, mark_read: bool) -> rusqlite::Result<super::reader::Article> {
        let item = self.db.query_row(
            "SELECT a.id, a.feed, a.title, a.author, coalesce(a.published, a.first_seen), a.link, f.site, coalesce(f.name, f.title),
                    coalesce(nullif(a.content, ''), a.summary, ''), a.attachments, a.starred, f.images
             FROM articles a JOIN feeds f ON f.id = a.feed WHERE a.id = ?1",
            [article],
            |row| Ok(super::reader::Article {
                id: row.get(0)?, feed: row.get(1)?, title: row.get(2)?, author: row.get(3)?, at: row.get(4)?,
                link: row.get(5)?, site: row.get(6)?, feed_title: row.get(7)?, content: row.get(8)?,
                attachments: serde_json::from_str(&row.get::<_, String>(9)?).unwrap_or_default(),
                starred: row.get(10)?, images: row.get(11)?,
            }),
        )?;
        if mark_read {
            self.set_read(article, true)?;
        }
        Ok(item)
    }
}

impl Store {
    /// Apply the scope and cursor to full-text matches before taking the page. Return plain snippets, never markup.
    pub fn search_articles(&self, query: &ArticleQuery, words: &str) -> rusqlite::Result<Vec<ArticleRow>> {
        let Some(pattern) = fts_query(words) else { return self.articles(query) };
        let (at, id) = query.before.map_or((i64::MAX, i64::MAX), |c| (c.at, c.id));
        let mut stmt = self.db.prepare_cached(
            // Sort matching ids first. Asking FTS for snippets during the sort can tokenize every matching document.
            "WITH page AS MATERIALIZED (
             SELECT a.id, coalesce(a.published, a.first_seen) AS at
             FROM articles_text JOIN articles a ON a.id = articles_text.rowid JOIN feeds f ON f.id = a.feed
             WHERE articles_text MATCH ?1 AND (?2 IS NULL OR a.feed = ?2) AND (?3 IS NULL OR f.folder = ?3)
                 AND (?4 = 0 OR a.read = 0) AND (?5 = 0 OR a.starred = 1)
                 AND (at < ?6 OR (at = ?6 AND a.id < ?7))
             ORDER BY at DESC, a.id DESC LIMIT ?8)
             SELECT a.id, a.feed, a.title, a.author, p.at, a.link, snippet(articles_text, 2, '', '', '…', 32), a.read, a.starred
             FROM page p CROSS JOIN articles_text JOIN articles a ON a.id = p.id
             WHERE articles_text.rowid = p.id AND articles_text MATCH ?1
             ORDER BY p.at DESC, p.id DESC",
        )?;
        let rows = stmt.query_map(params![pattern, query.feed, query.folder, query.unread, query.starred, at, id, query.limit.clamp(1, 500) as i64], |r| {
            Ok(ArticleRow {
                id: r.get(0)?, feed: r.get(1)?, title: r.get(2)?, author: r.get(3)?, at: r.get(4)?, link: r.get(5)?,
                preview: r.get(6)?, read: r.get(7)?, starred: r.get(8)?,
            })
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    fn populated(count: i64) -> Store {
        let db = Store::memory().unwrap();
        db.db.execute_batch("INSERT INTO folders (id, name) VALUES (1, 'Science');
            INSERT INTO feeds (id, address, added_at, folder) VALUES (1, 'https://a.example', 1, 1), (2, 'https://b.example', 1, NULL);").unwrap();
        db.db.execute("WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n < ?1)
            INSERT INTO articles (id, feed, key, title, author, text, read, starred, first_seen, seen_at)
            SELECT n, 1+n%2, n, 'Café ' || n, 'Ada', 'The sky at night ' || CASE WHEN n%10 = 0 THEN 'observatory' ELSE 'stars' END,
                   n%3 = 0, n%4 = 0, 100, 100 FROM seq", [count]).unwrap();
        db
    }

    #[test]
    fn search_keeps_the_scope_filters_and_cursor() {
        let db = populated(20);
        let mut q = ArticleQuery { folder: Some(1), limit: 2, ..Default::default() };
        let page = db.search_articles(&q, "cafe Ada nig").unwrap();
        assert_eq!(page.iter().map(|a| a.id).collect::<Vec<_>>(), [20, 18]);
        q.before = Some(Cursor { at: 100, id: 18 });
        q.unread = true;
        q.starred = true;
        assert_eq!(db.search_articles(&q, "sky").unwrap().iter().map(|a| a.id).collect::<Vec<_>>(), [16, 8]);
        q.feed = Some(2);
        assert!(db.search_articles(&q, "sky").unwrap().is_empty());
        assert_eq!(db.search_articles(&q, "  ").unwrap(), db.articles(&q).unwrap());
    }

    #[test]
    #[ignore = "timing check on a populated in-memory index"]
    fn search_ten_thousand_articles() {
        let db = populated(10_000);
        let q = ArticleQuery { limit: 60, ..Default::default() };
        for words in ["Ada obs", "night"] {
            let start = std::time::Instant::now();
            let page = db.search_articles(&q, words).unwrap();
            let elapsed = start.elapsed();
            eprintln!("{words}: {elapsed:?}");
            assert_eq!(page.len(), 60);
            assert!(elapsed.as_millis() < 100);
        }
    }
}
