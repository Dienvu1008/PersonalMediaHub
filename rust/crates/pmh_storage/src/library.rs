//! Media library and playlist persistence.

use crate::{now_ms, Database, Result};
use rusqlite::{params, OptionalExtension, Row};

#[derive(Debug, Clone, PartialEq)]
pub struct MediaRecord {
    pub id: i64,
    pub path: String,
    pub file_name: String,
    /// `audio`, `video`, `image` or `other`.
    pub media_type: String,
    pub mime_type: Option<String>,
    pub size_bytes: u64,
    pub modified_at: i64,
    pub added_at: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub favorite: bool,
    pub missing: bool,
    pub quick_hash: Option<String>,
    pub position_ms: u64,
    pub last_played_at: Option<i64>,
    pub source_url: Option<String>,
}

/// Fields written by the scanner. User state (favorite, position) is never touched by upserts.
#[derive(Debug, Clone, Default)]
pub struct MediaUpsert {
    pub path: String,
    pub file_name: String,
    pub media_type: String,
    pub mime_type: Option<String>,
    pub size_bytes: u64,
    pub modified_at: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub quick_hash: Option<String>,
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaSort {
    Name,
    DateAdded,
    Size,
    Duration,
    RecentlyPlayed,
}

#[derive(Debug, Clone, Default)]
pub struct MediaQuery {
    pub media_type: Option<String>,
    pub search: Option<String>,
    pub favorites_only: bool,
    pub include_missing: bool,
    pub sort: Option<MediaSort>,
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub item_count: u32,
}

const MCOLS: &str =
    "id,path,file_name,media_type,mime_type,size_bytes,modified_at,added_at,title,artist,album,\
duration_ms,favorite,missing,quick_hash,position_ms,last_played_at,source_url";

fn row_to_media(r: &Row) -> rusqlite::Result<MediaRecord> {
    Ok(MediaRecord {
        id: r.get(0)?,
        path: r.get(1)?,
        file_name: r.get(2)?,
        media_type: r.get(3)?,
        mime_type: r.get(4)?,
        size_bytes: r.get::<_, i64>(5)? as u64,
        modified_at: r.get(6)?,
        added_at: r.get(7)?,
        title: r.get(8)?,
        artist: r.get(9)?,
        album: r.get(10)?,
        duration_ms: r.get::<_, Option<i64>>(11)?.map(|v| v as u64),
        favorite: r.get::<_, i64>(12)? != 0,
        missing: r.get::<_, i64>(13)? != 0,
        quick_hash: r.get(14)?,
        position_ms: r.get::<_, i64>(15)? as u64,
        last_played_at: r.get(16)?,
        source_url: r.get(17)?,
    })
}

impl Database {
    /// Insert or refresh a scanned file. Returns the row id.
    pub fn upsert_media(&self, m: &MediaUpsert) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO media_files (path,file_name,media_type,mime_type,size_bytes,modified_at,added_at,title,artist,album,duration_ms,quick_hash,source_url,missing) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,0) \
             ON CONFLICT(path) DO UPDATE SET file_name=excluded.file_name, media_type=excluded.media_type, mime_type=excluded.mime_type, \
               size_bytes=excluded.size_bytes, modified_at=excluded.modified_at, title=excluded.title, artist=excluded.artist, \
               album=excluded.album, duration_ms=excluded.duration_ms, quick_hash=excluded.quick_hash, \
               source_url=COALESCE(excluded.source_url, media_files.source_url), missing=0",
            params![
                m.path,
                m.file_name,
                m.media_type,
                m.mime_type,
                m.size_bytes as i64,
                m.modified_at,
                now_ms(),
                m.title,
                m.artist,
                m.album,
                m.duration_ms.map(|v| v as i64),
                m.quick_hash,
                m.source_url,
            ],
        )?;
        Ok(
            conn.query_row("SELECT id FROM media_files WHERE path=?1", [&m.path], |r| {
                r.get(0)
            })?,
        )
    }

    pub fn get_media(&self, id: i64) -> Result<Option<MediaRecord>> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {MCOLS} FROM media_files WHERE id=?1"),
                [id],
                row_to_media,
            )
            .optional()?)
    }

    pub fn get_media_by_path(&self, path: &str) -> Result<Option<MediaRecord>> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {MCOLS} FROM media_files WHERE path=?1"),
                [path],
                row_to_media,
            )
            .optional()?)
    }

    pub fn query_media(&self, q: &MediaQuery) -> Result<Vec<MediaRecord>> {
        let mut sql = format!("SELECT {MCOLS} FROM media_files WHERE 1=1");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(t) = &q.media_type {
            sql.push_str(" AND media_type=?");
            args.push(t.clone().into());
        }
        if q.favorites_only {
            sql.push_str(" AND favorite=1");
        }
        if !q.include_missing {
            sql.push_str(" AND missing=0");
        }
        if let Some(s) = q
            .search
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            sql.push_str(" AND (file_name LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\' OR artist LIKE ? ESCAPE '\\' OR album LIKE ? ESCAPE '\\')");
            let pat = format!(
                "%{}%",
                s.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            for _ in 0..4 {
                args.push(pat.clone().into());
            }
        }
        let dir = if q.descending { "DESC" } else { "ASC" };
        let order = match q.sort.unwrap_or(MediaSort::DateAdded) {
            MediaSort::Name => format!("COALESCE(title,file_name) COLLATE NOCASE {dir}"),
            MediaSort::DateAdded => format!("added_at {dir}, id {dir}"),
            MediaSort::Size => format!("size_bytes {dir}"),
            MediaSort::Duration => format!("COALESCE(duration_ms,0) {dir}"),
            MediaSort::RecentlyPlayed => format!("COALESCE(last_played_at,0) {dir}"),
        };
        sql.push_str(&format!(" ORDER BY {order}"));
        let conn = self.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), row_to_media)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn set_favorite(&self, id: i64, fav: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE media_files SET favorite=?2 WHERE id=?1",
            params![id, fav as i64],
        )?;
        Ok(())
    }

    pub fn set_playback_position(&self, id: i64, position_ms: u64) -> Result<()> {
        self.lock().execute(
            "UPDATE media_files SET position_ms=?2, last_played_at=?3 WHERE id=?1",
            params![id, position_ms as i64, now_ms()],
        )?;
        Ok(())
    }

    pub fn set_media_duration(&self, id: i64, duration_ms: u64) -> Result<()> {
        self.lock().execute(
            "UPDATE media_files SET duration_ms=?2 WHERE id=?1 AND duration_ms IS NULL",
            params![id, duration_ms as i64],
        )?;
        Ok(())
    }

    pub fn set_missing(&self, id: i64, missing: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE media_files SET missing=?2 WHERE id=?1",
            params![id, missing as i64],
        )?;
        Ok(())
    }

    /// Removes only the library record; never touches the file on disk.
    pub fn delete_media_record(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM media_files WHERE id=?1", [id])?;
        Ok(())
    }

    /// Groups of records that share a quick hash and size (probable duplicates).
    pub fn find_duplicate_groups(&self) -> Result<Vec<Vec<MediaRecord>>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MCOLS} FROM media_files WHERE missing=0 AND quick_hash IS NOT NULL AND (quick_hash,size_bytes) IN \
             (SELECT quick_hash,size_bytes FROM media_files WHERE missing=0 AND quick_hash IS NOT NULL GROUP BY quick_hash,size_bytes HAVING COUNT(*)>1) \
             ORDER BY quick_hash,size_bytes,path"
        ))?;
        let rows = stmt
            .query_map([], row_to_media)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut groups: Vec<Vec<MediaRecord>> = Vec::new();
        for r in rows {
            match groups.last_mut() {
                Some(g) if g[0].quick_hash == r.quick_hash && g[0].size_bytes == r.size_bytes => {
                    g.push(r)
                }
                _ => groups.push(vec![r]),
            }
        }
        Ok(groups)
    }

    // ---- playlists ----

    pub fn create_playlist(&self, name: &str) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO playlists (name,created_at) VALUES (?1,?2)",
            params![name.trim(), now_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE playlists SET name=?2 WHERE id=?1",
            params![id, name.trim()],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM playlists WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn list_playlists(&self) -> Result<Vec<Playlist>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT p.id,p.name,p.created_at,(SELECT COUNT(*) FROM playlist_items i WHERE i.playlist_id=p.id) \
             FROM playlists p ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                item_count: r.get::<_, i64>(3)? as u32,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_to_playlist(&self, playlist_id: i64, media_id: i64) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO playlist_items (playlist_id,media_id,position) \
             VALUES (?1,?2,COALESCE((SELECT MAX(position)+1 FROM playlist_items WHERE playlist_id=?1),0))",
            params![playlist_id, media_id],
        )?;
        Ok(())
    }

    pub fn remove_playlist_item(&self, item_id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM playlist_items WHERE id=?1", [item_id])?;
        Ok(())
    }

    /// Items in order, as `(item_id, media)`. Missing files are included so the user can see them.
    pub fn playlist_items(&self, playlist_id: i64) -> Result<Vec<(i64, MediaRecord)>> {
        let conn = self.lock();
        let cols = MCOLS
            .split(',')
            .map(|c| format!("m.{c}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = conn.prepare(&format!(
            "SELECT i.id,{cols} FROM playlist_items i JOIN media_files m ON m.id=i.media_id \
             WHERE i.playlist_id=?1 ORDER BY i.position,i.id"
        ))?;
        let rows = stmt.query_map([playlist_id], |r| {
            let item: i64 = r.get(0)?;
            // shift columns by one
            let m = MediaRecord {
                id: r.get(1)?,
                path: r.get(2)?,
                file_name: r.get(3)?,
                media_type: r.get(4)?,
                mime_type: r.get(5)?,
                size_bytes: r.get::<_, i64>(6)? as u64,
                modified_at: r.get(7)?,
                added_at: r.get(8)?,
                title: r.get(9)?,
                artist: r.get(10)?,
                album: r.get(11)?,
                duration_ms: r.get::<_, Option<i64>>(12)?.map(|v| v as u64),
                favorite: r.get::<_, i64>(13)? != 0,
                missing: r.get::<_, i64>(14)? != 0,
                quick_hash: r.get(15)?,
                position_ms: r.get::<_, i64>(16)? as u64,
                last_played_at: r.get(17)?,
                source_url: r.get(18)?,
            };
            Ok((item, m))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Move an item to `new_index` (0-based) within its playlist and renumber positions.
    pub fn move_playlist_item(
        &self,
        playlist_id: i64,
        item_id: i64,
        new_index: usize,
    ) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM playlist_items WHERE playlist_id=?1 ORDER BY position,id",
            )?;
            let v = stmt
                .query_map([playlist_id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v
        };
        if let Some(cur) = ids.iter().position(|i| *i == item_id) {
            let id = ids.remove(cur);
            ids.insert(new_index.min(ids.len()), id);
            for (pos, id) in ids.iter().enumerate() {
                tx.execute(
                    "UPDATE playlist_items SET position=?2 WHERE id=?1",
                    params![id, pos as i64],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(path: &str, ty: &str) -> MediaUpsert {
        MediaUpsert {
            path: path.into(),
            file_name: path.rsplit('/').next().unwrap().into(),
            media_type: ty.into(),
            size_bytes: 100,
            modified_at: 1,
            ..Default::default()
        }
    }

    #[test]
    fn upsert_keeps_user_state() {
        let db = Database::open_in_memory().unwrap();
        let id = db.upsert_media(&up("/m/a.mp3", "audio")).unwrap();
        db.set_favorite(id, true).unwrap();
        db.set_playback_position(id, 4200).unwrap();
        let mut again = up("/m/a.mp3", "audio");
        again.title = Some("Title".into());
        assert_eq!(db.upsert_media(&again).unwrap(), id);
        let m = db.get_media(id).unwrap().unwrap();
        assert!(m.favorite);
        assert_eq!(m.position_ms, 4200);
        assert_eq!(m.title.as_deref(), Some("Title"));
    }

    #[test]
    fn query_filters_search_and_sort() {
        let db = Database::open_in_memory().unwrap();
        let mut a = up("/m/Alpha.mp3", "audio");
        a.artist = Some("The 100% Band".into());
        let a_id = db.upsert_media(&a).unwrap();
        db.upsert_media(&up("/m/beta.mp4", "video")).unwrap();
        let mut c = up("/m/gamma.mp3", "audio");
        c.size_bytes = 5;
        let c_id = db.upsert_media(&c).unwrap();
        db.set_favorite(c_id, true).unwrap();

        let audio = db
            .query_media(&MediaQuery {
                media_type: Some("audio".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(audio.len(), 2);
        let favs = db
            .query_media(&MediaQuery {
                favorites_only: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(favs.len(), 1);
        // LIKE wildcards in user input are literal
        let pct = db
            .query_media(&MediaQuery {
                search: Some("100%".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(pct.len(), 1);
        assert_eq!(pct[0].id, a_id);
        let any = db
            .query_media(&MediaQuery {
                search: Some("%".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(any.len(), 1, "a lone % must not match everything");
        let by_size = db
            .query_media(&MediaQuery {
                sort: Some(MediaSort::Size),
                descending: false,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_size[0].id, c_id);
        let by_name = db
            .query_media(&MediaQuery {
                sort: Some(MediaSort::Name),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_name[0].file_name, "Alpha.mp3");
    }

    #[test]
    fn missing_files_are_hidden_but_kept() {
        let db = Database::open_in_memory().unwrap();
        let id = db.upsert_media(&up("/m/a.mp3", "audio")).unwrap();
        db.set_missing(id, true).unwrap();
        assert!(db.query_media(&MediaQuery::default()).unwrap().is_empty());
        assert_eq!(
            db.query_media(&MediaQuery {
                include_missing: true,
                ..Default::default()
            })
            .unwrap()
            .len(),
            1
        );
        db.upsert_media(&up("/m/a.mp3", "audio")).unwrap();
        assert!(
            !db.get_media(id).unwrap().unwrap().missing,
            "re-scan clears the missing flag"
        );
    }

    #[test]
    fn duplicate_groups_use_hash_and_size() {
        let db = Database::open_in_memory().unwrap();
        for (p, h, s) in [
            ("/a/1.mp3", "H1", 10),
            ("/b/1.mp3", "H1", 10),
            ("/c/x.mp3", "H2", 10),
            ("/d/y.mp3", "H1", 11),
        ] {
            let mut m = up(p, "audio");
            m.quick_hash = Some(h.into());
            m.size_bytes = s;
            db.upsert_media(&m).unwrap();
        }
        let groups = db.find_duplicate_groups().unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
    }

    #[test]
    fn playlists_keep_order_and_cascade() {
        let db = Database::open_in_memory().unwrap();
        let a = db.upsert_media(&up("/m/a.mp3", "audio")).unwrap();
        let b = db.upsert_media(&up("/m/b.mp3", "audio")).unwrap();
        let c = db.upsert_media(&up("/m/c.mp3", "audio")).unwrap();
        let p = db.create_playlist("  Road trip ").unwrap();
        assert!(db.create_playlist("Road trip").is_err(), "names are unique");
        for m in [a, b, c] {
            db.add_to_playlist(p, m).unwrap();
        }
        let items = db.playlist_items(p).unwrap();
        assert_eq!(
            items.iter().map(|(_, m)| m.id).collect::<Vec<_>>(),
            vec![a, b, c]
        );
        db.move_playlist_item(p, items[2].0, 0).unwrap();
        let moved = db.playlist_items(p).unwrap();
        assert_eq!(
            moved.iter().map(|(_, m)| m.id).collect::<Vec<_>>(),
            vec![c, a, b]
        );
        assert_eq!(db.list_playlists().unwrap()[0].item_count, 3);
        db.remove_playlist_item(moved[0].0).unwrap();
        assert_eq!(db.playlist_items(p).unwrap().len(), 2);
        db.delete_media_record(a).unwrap();
        assert_eq!(
            db.playlist_items(p).unwrap().len(),
            1,
            "deleting media removes it from playlists"
        );
        db.delete_playlist(p).unwrap();
        assert!(db.list_playlists().unwrap().is_empty());
    }
}
