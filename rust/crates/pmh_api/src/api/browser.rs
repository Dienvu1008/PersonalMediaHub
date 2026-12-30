//! Browser history and bookmarks (stored locally in SQLite).

use pmh_domain::url_policy::parse_download_url;

#[derive(Debug, Clone)]
pub struct HistoryItem {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub visited_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct BookmarkItem {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub created_at_ms: i64,
}

fn db() -> Result<std::sync::Arc<pmh_storage::Database>, String> {
    Ok(crate::engine::get()?.manager.database().clone())
}

/// Only http(s) pages are recorded; `about:`, `data:` and similar are ignored.
fn recordable(url: &str) -> bool {
    parse_download_url(url).is_ok()
}

pub async fn record_visit(url: String, title: String) -> Result<(), String> {
    if !recordable(&url) {
        return Ok(());
    }
    db()?.add_history(&url, &title).map_err(|e| e.to_string())
}

pub async fn list_history(limit: u32) -> Result<Vec<HistoryItem>, String> {
    Ok(db()?
        .list_history(limit.clamp(1, 1000))
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|h| HistoryItem {
            id: h.id,
            url: h.url,
            title: h.title,
            visited_at_ms: h.visited_at,
        })
        .collect())
}

pub async fn delete_history_item(id: i64) -> Result<(), String> {
    db()?.delete_history_entry(id).map_err(|e| e.to_string())
}

pub async fn clear_history() -> Result<(), String> {
    db()?.clear_history().map_err(|e| e.to_string())
}

pub async fn add_bookmark(url: String, title: String) -> Result<(), String> {
    if !recordable(&url) {
        return Err("Only web pages can be bookmarked".into());
    }
    db()?.add_bookmark(&url, &title).map_err(|e| e.to_string())
}

pub async fn remove_bookmark(url: String) -> Result<(), String> {
    db()?.remove_bookmark(&url).map_err(|e| e.to_string())
}

pub async fn is_bookmarked(url: String) -> Result<bool, String> {
    db()?.is_bookmarked(&url).map_err(|e| e.to_string())
}

pub async fn list_bookmarks() -> Result<Vec<BookmarkItem>, String> {
    Ok(db()?
        .list_bookmarks()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|b| BookmarkItem {
            id: b.id,
            url: b.url,
            title: b.title,
            created_at_ms: b.created_at,
        })
        .collect())
}
