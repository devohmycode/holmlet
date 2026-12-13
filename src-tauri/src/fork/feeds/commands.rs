//! What the reader's page asks of the database: the feeds, a page of articles, marking them read or starred, opening one.
//!
//! The page's connection is its own, opened at the first request and kept: SQLite in WAL mode lets it read while the fetching
//! thread writes, and its few writes (read, starred) wait out the thread's. Before the reader is first used there is no database,
//! and the lists are empty without one being made.

use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

use super::store::{ArticleQuery, ArticleRow, FeedRow, FolderRow, Store};
use super::worker;

static PAGE: OnceLock<Mutex<Option<Store>>> = OnceLock::new();

/// Runs `f` on the page's connection; `None` when the reader has no database yet.
pub(super) fn with<T>(app: &AppHandle, f: impl FnOnce(&mut Store) -> rusqlite::Result<T>) -> Result<Option<T>, String> {
    let mut slot = PAGE.get_or_init(|| Mutex::new(None)).lock().map_err(|_| "failed".to_string())?;
    if slot.is_none() {
        let path = worker::database(app).ok_or("app-data")?;
        if !path.exists() {
            return Ok(None);
        }
        *slot = Some(Store::open(&path).map_err(|e| e.to_string())?);
    }
    let store = slot.as_mut().expect("opened above");
    f(store).map(Some).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct Feeds {
    feeds: Vec<FeedRow>,
    folders: Vec<FolderRow>,
}

#[tauri::command]
pub fn holmlet_feeds_list(app: AppHandle) -> Result<Feeds, String> {
    let lists = with(&app, |s| Ok((s.feeds()?, s.folders()?)))?.unwrap_or_default();
    Ok(Feeds { feeds: lists.0, folders: lists.1 })
}

#[tauri::command]
pub fn holmlet_feeds_articles(app: AppHandle, query: ArticleQuery) -> Result<Vec<ArticleRow>, String> {
    Ok(with(&app, |s| s.articles(&query))?.unwrap_or_default())
}

#[tauri::command]
pub fn holmlet_feeds_mark(app: AppHandle, articles: Vec<i64>, read: bool) -> Result<(), String> {
    with(&app, |s| s.mark(&articles, read)).map(|_| ())
}

#[tauri::command]
pub fn holmlet_feeds_star(app: AppHandle, article: i64, starred: bool) -> Result<(), String> {
    with(&app, |s| s.set_starred(article, starred)).map(|_| ())
}

/// Marks read what the page showed: the articles of the feed, the folder or all feeds that arrived by `until`.
#[tauri::command]
pub fn holmlet_feeds_mark_all(app: AppHandle, feed: Option<i64>, folder: Option<i64>, until: i64) -> Result<usize, String> {
    Ok(with(&app, |s| s.mark_all(feed, folder, until))?.unwrap_or(0))
}

/// Opens the article's page in the browser and marks it read. The address comes from the database, never from the page.
#[tauri::command]
pub fn holmlet_feeds_open(app: AppHandle, article: i64) -> Result<(), String> {
    let link = with(&app, |s| s.link(article))?.flatten().ok_or("not-found")?;
    if !(link.starts_with("https://") || link.starts_with("http://")) {
        return Err("not-found".into());
    }
    crate::open_url(&link)?;
    with(&app, |s| s.mark(&[article], true)).map(|_| ())
}
