//! What the reader's page asks of the database: the feeds, a page of articles, marking them read or starred, opening one.
//!
//! The page's connection is its own, opened at the first request and kept: SQLite in WAL mode lets it read while the fetching
//! thread writes, and its few writes (read, starred) wait out the thread's. Before the reader is first used there is no database,
//! and the lists are empty without one being made.

use std::sync::{Mutex, OnceLock};

use tauri::AppHandle;

use super::store::{ArticleQuery, ArticleRow, Edit, FeedRow, FolderRow, Store};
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

// ---------- Subscriptions (Settings > Feeds) ----------

/// The largest OPML file read.
const MAX_OPML: u64 = 4 * 1024 * 1024;

/// Runs `f` on the page's connection, making the database first if the reader has none yet: subscribing is its first use.
fn with_new<T>(app: &AppHandle, f: impl FnOnce(&mut Store) -> rusqlite::Result<T>) -> Result<T, String> {
    {
        let mut slot = PAGE.get_or_init(|| Mutex::new(None)).lock().map_err(|_| "failed".to_string())?;
        if slot.is_none() {
            let path = worker::database(app).ok_or("app-data")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|_| "app-data".to_string())?;
            }
            *slot = Some(Store::open(&path).map_err(|e| e.to_string())?);
        }
    }
    with(app, f)?.ok_or_else(|| "failed".to_string())
}

/// The feeds at an address: the address itself when it is one, else those its page names or its site has at the usual places.
#[tauri::command]
pub async fn holmlet_feeds_discover(address: String) -> Result<Vec<super::discover::Candidate>, String> {
    let address = address.trim();
    let address = if address.contains("://") { address.to_string() } else { format!("https://{address}") };
    super::discover::discover(&address).await
}

/// Subscribes to the feed at `address`, in `folder`, and fetches it at once. Gives its id; an address already followed gives
/// the feed already there.
#[tauri::command]
pub fn holmlet_feeds_subscribe(app: AppHandle, address: String, folder: Option<i64>) -> Result<i64, String> {
    let now = unix_now();
    let feed = with_new(&app, |s| {
        let id = s.add_feed(address.trim(), now)?;
        if folder.is_some() {
            s.edit_feed(id, &Edit::Folder(folder))?;
        }
        Ok(id)
    })?;
    worker::holmlet_feeds_refresh(app, Some(feed))?;
    Ok(feed)
}

#[tauri::command]
pub fn holmlet_feeds_edit(app: AppHandle, feed: i64, edit: Edit) -> Result<(), String> {
    let resume = edit == Edit::Resume;
    with(&app, |s| s.edit_feed(feed, &edit))?;
    if resume {
        worker::holmlet_feeds_refresh(app, Some(feed))?;
    }
    Ok(())
}

/// Unsubscribes: the feed goes with its articles.
#[tauri::command]
pub fn holmlet_feeds_remove(app: AppHandle, feed: i64) -> Result<(), String> {
    with(&app, |s| s.remove_feed(feed)).map(|_| ())
}

#[tauri::command]
pub fn holmlet_feeds_folder_add(app: AppHandle, name: String) -> Result<i64, String> {
    if name.trim().is_empty() {
        return Err("empty".into());
    }
    with_new(&app, |s| s.add_folder(&name))
}

#[tauri::command]
pub fn holmlet_feeds_folder_rename(app: AppHandle, folder: i64, name: String) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("empty".into());
    }
    with(&app, |s| s.rename_folder(folder, &name)).map(|_| ())
}

#[tauri::command]
pub fn holmlet_feeds_folder_remove(app: AppHandle, folder: i64) -> Result<(), String> {
    with(&app, |s| s.remove_folder(folder)).map(|_| ())
}

/// Asks for an OPML file and subscribes to the feeds it lists that are not followed yet, in their folders, then fetches them.
/// Gives how many were added; None when the picker was cancelled. Errors: unreadable, too-big, empty (no feed in the file).
#[tauri::command]
pub async fn holmlet_feeds_import(app: AppHandle, window: tauri::WebviewWindow) -> Result<Option<usize>, String> {
    use std::io::Read;
    let what = crate::picker::Pick::File { name: "OPML", exts: &["opml", "xml"], dir: None };
    let Some(path) = crate::picker::pick(what, &window).await else { return Ok(None) };
    let mut text = String::new();
    std::fs::File::open(&path).and_then(|f| f.take(MAX_OPML + 1).read_to_string(&mut text)).map_err(|_| "unreadable")?;
    if text.len() as u64 > MAX_OPML {
        return Err("too-big".into());
    }
    let outlines = super::opml::read(&text);
    if outlines.is_empty() {
        return Err("empty".into());
    }
    let added = with_new(&app, |s| s.import_opml(&outlines, unix_now()))?;
    if added > 0 {
        worker::holmlet_feeds_refresh(app, None)?;
    }
    Ok(Some(added))
}

/// Writes every subscription, with its folder, to an OPML file in Documents\Holmlet; gives its path.
#[tauri::command]
pub fn holmlet_feeds_export(app: AppHandle) -> Result<String, String> {
    use tauri::Manager;
    let outlines = with(&app, |s| s.export_opml())?.unwrap_or_default();
    let dir = app.path().document_dir().map_err(|_| "no-folder")?.join("Holmlet");
    std::fs::create_dir_all(&dir).map_err(|_| "write")?;
    let date = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
    let path = dir.join(format!("Feeds {date}.opml"));
    crate::write_atomic(&path, super::opml::write(&outlines).as_bytes()).map_err(|_| "write")?;
    Ok(path.to_string_lossy().into_owned())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[tauri::command]
pub fn holmlet_feeds_search(app: AppHandle, query: ArticleQuery, words: String) -> Result<Vec<ArticleRow>, String> {
    Ok(with(&app, |s| s.search_articles(&query, &words))?.unwrap_or_default())
}
