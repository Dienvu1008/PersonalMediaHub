//! Media library, playlists, storage maintenance.

use pmh_storage::{MediaQuery, MediaRecord, MediaSort};
use std::path::{Path, PathBuf};

fn db() -> Result<std::sync::Arc<pmh_storage::Database>, String> {
    Ok(crate::engine::get()?.manager.database().clone())
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Debug, Clone)]
pub struct MediaItem {
    pub id: i64,
    pub path: String,
    pub file_name: String,
    /// `audio`, `video`, `image` or `other`.
    pub media_type: String,
    pub mime_type: Option<String>,
    pub size_bytes: u64,
    pub added_at_ms: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub favorite: bool,
    pub missing: bool,
    pub position_ms: u64,
    pub source_url: Option<String>,
}

impl From<MediaRecord> for MediaItem {
    fn from(m: MediaRecord) -> Self {
        MediaItem {
            id: m.id,
            path: m.path,
            file_name: m.file_name,
            media_type: m.media_type,
            mime_type: m.mime_type,
            size_bytes: m.size_bytes,
            added_at_ms: m.added_at,
            title: m.title,
            artist: m.artist,
            album: m.album,
            duration_ms: m.duration_ms,
            favorite: m.favorite,
            missing: m.missing,
            position_ms: m.position_ms,
            source_url: m.source_url,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySort {
    Name,
    DateAdded,
    Size,
    Duration,
    RecentlyPlayed,
}

#[derive(Debug, Clone)]
pub struct LibraryQuery {
    pub media_type: Option<String>,
    pub search: Option<String>,
    pub favorites_only: bool,
    pub include_missing: bool,
    pub sort: LibrarySort,
    pub descending: bool,
}

#[derive(Debug, Clone)]
pub struct ScanSummary {
    pub indexed: u32,
    pub marked_missing: u32,
    pub errors: u32,
}

pub async fn scan_folder(dir: String, recursive: bool) -> Result<ScanSummary, String> {
    let db = db()?;
    // File I/O and tag parsing can be slow on big folders; keep it off the async workers.
    let r = tokio::task::spawn_blocking(move || {
        pmh_metadata::scan_dir(&db, Path::new(&dir), recursive)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(ScanSummary {
        indexed: r.indexed,
        marked_missing: r.marked_missing,
        errors: r.errors,
    })
}

pub async fn index_file(path: String, source_url: Option<String>) -> Result<MediaItem, String> {
    let db = db()?;
    let db2 = db.clone();
    let id = tokio::task::spawn_blocking(move || {
        pmh_metadata::index_file(&db2, Path::new(&path), source_url.as_deref())
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    db.get_media(id)
        .map_err(err)?
        .map(Into::into)
        .ok_or_else(|| "indexed file vanished".to_string())
}

pub async fn query_library(q: LibraryQuery) -> Result<Vec<MediaItem>, String> {
    let sort = match q.sort {
        LibrarySort::Name => MediaSort::Name,
        LibrarySort::DateAdded => MediaSort::DateAdded,
        LibrarySort::Size => MediaSort::Size,
        LibrarySort::Duration => MediaSort::Duration,
        LibrarySort::RecentlyPlayed => MediaSort::RecentlyPlayed,
    };
    let rows = db()?
        .query_media(&MediaQuery {
            media_type: q.media_type,
            search: q.search,
            favorites_only: q.favorites_only,
            include_missing: q.include_missing,
            sort: Some(sort),
            descending: q.descending,
        })
        .map_err(err)?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn set_favorite(id: i64, favorite: bool) -> Result<(), String> {
    db()?.set_favorite(id, favorite).map_err(err)
}

pub async fn save_playback_position(
    id: i64,
    position_ms: u64,
    duration_ms: Option<u64>,
) -> Result<(), String> {
    let db = db()?;
    db.set_playback_position(id, position_ms).map_err(err)?;
    if let Some(d) = duration_ms.filter(|d| *d > 0) {
        db.set_media_duration(id, d).map_err(err)?;
    }
    Ok(())
}

/// Remove an item from the library. The file is deleted only when `delete_file` is true,
/// which the UI sets only after an explicit confirmation.
pub async fn delete_media(id: i64, delete_file: bool) -> Result<(), String> {
    let db = db()?;
    if let Some(m) = db.get_media(id).map_err(err)? {
        if delete_file {
            match std::fs::remove_file(&m.path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Could not delete the file: {e}")),
            }
        }
        db.delete_media_record(id).map_err(err)?;
    }
    Ok(())
}

/// Embedded album art for an audio file (raw image bytes), if present.
pub async fn get_cover_art(id: i64) -> Result<Option<Vec<u8>>, String> {
    let db = db()?;
    let Some(m) = db.get_media(id).map_err(err)? else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || pmh_metadata::read_cover(Path::new(&m.path)))
        .await
        .map_err(err)
}

pub async fn find_duplicates() -> Result<Vec<Vec<MediaItem>>, String> {
    Ok(db()?
        .find_duplicate_groups()
        .map_err(err)?
        .into_iter()
        .map(|g| g.into_iter().map(Into::into).collect())
        .collect())
}

// ---- playlists ----

#[derive(Debug, Clone)]
pub struct PlaylistView {
    pub id: i64,
    pub name: String,
    pub item_count: u32,
}

#[derive(Debug, Clone)]
pub struct PlaylistEntry {
    pub item_id: i64,
    pub media: MediaItem,
}

pub async fn list_playlists() -> Result<Vec<PlaylistView>, String> {
    Ok(db()?
        .list_playlists()
        .map_err(err)?
        .into_iter()
        .map(|p| PlaylistView {
            id: p.id,
            name: p.name,
            item_count: p.item_count,
        })
        .collect())
}

pub async fn create_playlist(name: String) -> Result<i64, String> {
    if name.trim().is_empty() {
        return Err("Enter a name for the playlist".into());
    }
    db()?.create_playlist(&name).map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            "A playlist with this name already exists".to_string()
        } else {
            e.to_string()
        }
    })
}

pub async fn rename_playlist(id: i64, name: String) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Enter a name for the playlist".into());
    }
    db()?.rename_playlist(id, &name).map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            "A playlist with this name already exists".to_string()
        } else {
            e.to_string()
        }
    })
}

pub async fn delete_playlist(id: i64) -> Result<(), String> {
    db()?.delete_playlist(id).map_err(err)
}

pub async fn add_to_playlist(playlist_id: i64, media_id: i64) -> Result<(), String> {
    db()?.add_to_playlist(playlist_id, media_id).map_err(err)
}

pub async fn remove_playlist_item(item_id: i64) -> Result<(), String> {
    db()?.remove_playlist_item(item_id).map_err(err)
}

pub async fn move_playlist_item(
    playlist_id: i64,
    item_id: i64,
    new_index: u32,
) -> Result<(), String> {
    db()?
        .move_playlist_item(playlist_id, item_id, new_index as usize)
        .map_err(err)
}

pub async fn playlist_entries(playlist_id: i64) -> Result<Vec<PlaylistEntry>, String> {
    Ok(db()?
        .playlist_items(playlist_id)
        .map_err(err)?
        .into_iter()
        .map(|(item_id, m)| PlaylistEntry {
            item_id,
            media: m.into(),
        })
        .collect())
}

// ---- storage maintenance ----

#[derive(Debug, Clone)]
pub struct StorageReport {
    pub database_ok: bool,
    pub schema_version: i64,
    /// Completed downloads whose file no longer exists.
    pub missing_download_files: u32,
    /// Library entries whose file no longer exists.
    pub missing_library_files: u32,
    /// `.part` files in the download folder that no download refers to.
    pub orphaned_part_files: Vec<String>,
    pub orphaned_bytes: u64,
}

fn orphaned_parts(
    dir: &Path,
    referenced: &std::collections::HashSet<PathBuf>,
) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        let is_part = p.extension().and_then(|x| x.to_str()) == Some("part");
        if is_part
            && e.file_type().map(|t| t.is_file()).unwrap_or(false)
            && !referenced.contains(&p)
        {
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((p.to_string_lossy().to_string(), size));
        }
    }
    out
}

fn referenced_parts(db: &pmh_storage::Database) -> std::collections::HashSet<PathBuf> {
    db.list_jobs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|j| j.temp_path.map(PathBuf::from))
        .collect()
}

/// Read-only consistency check. Nothing is changed or deleted.
pub async fn check_storage(download_dir: String) -> Result<StorageReport, String> {
    let db = db()?;
    let db2 = db.clone();
    tokio::task::spawn_blocking(move || -> Result<StorageReport, String> {
        let jobs = db2.list_jobs().map_err(err)?;
        let missing_download_files = jobs
            .iter()
            .filter(|j| j.state == pmh_domain::JobState::Completed)
            .filter(|j| {
                j.final_path
                    .as_deref()
                    .map(|p| !Path::new(p).exists())
                    .unwrap_or(true)
            })
            .count() as u32;
        let missing_library_files = db2
            .query_media(&MediaQuery {
                include_missing: true,
                ..Default::default()
            })
            .map_err(err)?
            .iter()
            .filter(|m| m.missing || !Path::new(&m.path).exists())
            .count() as u32;
        let orphans = orphaned_parts(Path::new(&download_dir), &referenced_parts(&db2));
        Ok(StorageReport {
            database_ok: db2.integrity_check().map_err(err)?,
            schema_version: db2.schema_version().map_err(err)?,
            missing_download_files,
            missing_library_files,
            orphaned_bytes: orphans.iter().map(|(_, s)| *s).sum(),
            orphaned_part_files: orphans.into_iter().map(|(p, _)| p).collect(),
        })
    })
    .await
    .map_err(err)?
}

/// Delete orphaned `.part` files in `download_dir`. Only unreferenced `.part` files are touched.
/// Returns the number of files removed.
pub async fn clean_orphaned_parts(download_dir: String) -> Result<u32, String> {
    let db = db()?;
    tokio::task::spawn_blocking(move || {
        let mut n = 0;
        for (p, _) in orphaned_parts(Path::new(&download_dir), &referenced_parts(&db)) {
            if std::fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
        n
    })
    .await
    .map_err(err)
}

/// Write a consistent copy of the database to `dest_path` (a file path, must not exist).
pub async fn backup_database(dest_path: String) -> Result<(), String> {
    let db = db()?;
    let dest = PathBuf::from(&dest_path);
    if dest.exists() {
        return Err("The backup file already exists. Choose a new file name.".into());
    }
    tokio::task::spawn_blocking(move || db.backup_to(&dest).map_err(err))
        .await
        .map_err(err)?
}

/// Validate a backup and schedule it to replace the database on the next start.
/// The current database is kept as `<name>.before-restore-<timestamp>`.
pub async fn schedule_restore(backup_path: String) -> Result<(), String> {
    let src = PathBuf::from(&backup_path);
    let live = crate::engine::db_path()?;
    tokio::task::spawn_blocking(move || {
        let check = pmh_storage::Database::open_read_only_check(&src).map_err(err)?;
        if !check.0 {
            return Err("The selected file is not a valid PMH backup.".to_string());
        }
        if check.1 > pmh_storage::latest_version() {
            return Err("This backup was made by a newer version of the app.".to_string());
        }
        let pending = crate::engine::pending_restore_path(&live);
        std::fs::copy(&src, &pending).map_err(|e| format!("Could not stage the backup: {e}"))?;
        Ok(())
    })
    .await
    .map_err(err)?
}
