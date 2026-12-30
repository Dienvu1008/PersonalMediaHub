//! SQLite persistence for Personal Media Hub.

mod library;
mod migrations;
mod restore;

pub use restore::{apply_pending_restore, pending_restore_path};

pub use library::*;

use pmh_domain::{DownloadJob, ErrorKind, JobPriority, JobState, PmhError};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Mutex;

pub use migrations::latest_version;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("job not found: {0}")]
    NotFound(String),
    #[error("invalid state transition {from:?} -> {to:?}")]
    InvalidTransition { from: JobState, to: JobState },
}

impl From<StorageError> for PmhError {
    fn from(e: StorageError) -> Self {
        PmhError::new(ErrorKind::Storage, e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StorageError>;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Partial progress / metadata update applied to a job.
#[derive(Debug, Default, Clone)]
pub struct JobMeta {
    pub total_bytes: Option<Option<u64>>,
    pub etag: Option<Option<String>>,
    pub last_modified: Option<Option<String>>,
    pub mime_type: Option<Option<String>>,
    pub accepts_ranges: Option<Option<bool>>,
    pub file_name: Option<String>,
    pub temp_path: Option<Option<String>>,
    pub final_path: Option<Option<String>>,
}

pub struct Database {
    conn: Mutex<Connection>,
}

const COLS: &str = "id,url,file_name,dest_dir,final_path,temp_path,state,priority,total_bytes,\
downloaded_bytes,etag,last_modified,mime_type,accepts_ranges,error_kind,error_message,\
attempt_count,speed_limit_bps,name_locked,expected_sha256,created_at,updated_at,completed_at";

fn row_to_job(r: &Row) -> rusqlite::Result<DownloadJob> {
    let state: String = r.get(6)?;
    let err_kind: Option<String> = r.get(14)?;
    Ok(DownloadJob {
        id: r.get(0)?,
        url: r.get(1)?,
        file_name: r.get(2)?,
        dest_dir: r.get(3)?,
        final_path: r.get(4)?,
        temp_path: r.get(5)?,
        state: JobState::parse(&state).unwrap_or(JobState::Failed),
        priority: JobPriority::from_i64(r.get(7)?),
        total_bytes: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
        downloaded_bytes: r.get::<_, i64>(9)? as u64,
        etag: r.get(10)?,
        last_modified: r.get(11)?,
        mime_type: r.get(12)?,
        accepts_ranges: r.get::<_, Option<i64>>(13)?.map(|v| v != 0),
        error_kind: err_kind.as_deref().map(ErrorKind::parse),
        error_message: r.get(15)?,
        attempt_count: r.get::<_, i64>(16)? as u32,
        speed_limit_bps: r.get::<_, Option<i64>>(17)?.map(|v| v as u64),
        name_locked: r.get::<_, i64>(18)? != 0,
        expected_sha256: r.get(19)?,
        created_at: r.get(20)?,
        updated_at: r.get(21)?,
        completed_at: r.get(22)?,
    })
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_connection(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .lock()
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    pub fn integrity_check(&self) -> Result<bool> {
        let s: String = self
            .lock()
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(s == "ok")
    }

    pub fn insert_job(&self, job: &DownloadJob) -> Result<()> {
        self.lock().execute(
            &format!("INSERT INTO download_jobs ({COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)"),
            params![
                job.id,
                job.url,
                job.file_name,
                job.dest_dir,
                job.final_path,
                job.temp_path,
                job.state.as_str(),
                job.priority as i64,
                job.total_bytes.map(|v| v as i64),
                job.downloaded_bytes as i64,
                job.etag,
                job.last_modified,
                job.mime_type,
                job.accepts_ranges.map(|b| b as i64),
                job.error_kind.map(|k| k.as_str()),
                job.error_message,
                job.attempt_count as i64,
                job.speed_limit_bps.map(|v| v as i64),
                job.name_locked as i64,
                job.expected_sha256,
                job.created_at,
                job.updated_at,
                job.completed_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_job(&self, id: &str) -> Result<Option<DownloadJob>> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {COLS} FROM download_jobs WHERE id=?1"),
                [id],
                row_to_job,
            )
            .optional()?)
    }

    pub fn list_jobs(&self) -> Result<Vec<DownloadJob>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLS} FROM download_jobs ORDER BY created_at DESC, id"
        ))?;
        let rows = stmt.query_map([], row_to_job)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn list_jobs_in_states(&self, states: &[JobState]) -> Result<Vec<DownloadJob>> {
        Ok(self
            .list_jobs()?
            .into_iter()
            .filter(|j| states.contains(&j.state))
            .collect())
    }

    /// Find a job for the same URL that has not been cancelled or failed.
    pub fn find_live_job_by_url(&self, url: &str) -> Result<Option<DownloadJob>> {
        Ok(self
            .lock()
            .query_row(
                &format!(
                    "SELECT {COLS} FROM download_jobs WHERE url=?1 \
                     AND state NOT IN ('failed','cancelled') ORDER BY created_at DESC LIMIT 1"
                ),
                [url],
                row_to_job,
            )
            .optional()?)
    }

    /// Atomically validate and persist a state transition. `error` is stored
    /// for Failed/Interrupted/Retrying and cleared otherwise.
    pub fn transition(
        &self,
        id: &str,
        to: JobState,
        error: Option<(ErrorKind, &str)>,
    ) -> Result<DownloadJob> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let job = tx
            .query_row(
                &format!("SELECT {COLS} FROM download_jobs WHERE id=?1"),
                [id],
                row_to_job,
            )
            .optional()?
            .ok_or_else(|| StorageError::NotFound(id.to_string()))?;
        if !job.state.can_transition_to(to) {
            return Err(StorageError::InvalidTransition {
                from: job.state,
                to,
            });
        }
        let now = now_ms();
        let completed_at = if to == JobState::Completed {
            Some(now)
        } else {
            None
        };
        let (ek, em) = match error {
            Some((k, m)) => (Some(k.as_str()), Some(m.to_string())),
            None => (None, None),
        };
        tx.execute(
            "UPDATE download_jobs SET state=?2, updated_at=?3, completed_at=COALESCE(?4,completed_at), \
             error_kind=?5, error_message=?6 WHERE id=?1",
            params![id, to.as_str(), now, completed_at, ek, em],
        )?;
        let updated = tx.query_row(
            &format!("SELECT {COLS} FROM download_jobs WHERE id=?1"),
            [id],
            row_to_job,
        )?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn update_progress(&self, id: &str, downloaded: u64) -> Result<()> {
        self.lock().execute(
            "UPDATE download_jobs SET downloaded_bytes=?2, updated_at=?3 WHERE id=?1",
            params![id, downloaded as i64, now_ms()],
        )?;
        Ok(())
    }

    pub fn update_meta(&self, id: &str, m: &JobMeta) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let now = now_ms();
        if let Some(v) = &m.total_bytes {
            tx.execute(
                "UPDATE download_jobs SET total_bytes=?2 WHERE id=?1",
                params![id, v.map(|x| x as i64)],
            )?;
        }
        if let Some(v) = &m.etag {
            tx.execute(
                "UPDATE download_jobs SET etag=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        if let Some(v) = &m.last_modified {
            tx.execute(
                "UPDATE download_jobs SET last_modified=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        if let Some(v) = &m.mime_type {
            tx.execute(
                "UPDATE download_jobs SET mime_type=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        if let Some(v) = &m.accepts_ranges {
            tx.execute(
                "UPDATE download_jobs SET accepts_ranges=?2 WHERE id=?1",
                params![id, v.map(|b| b as i64)],
            )?;
        }
        if let Some(v) = &m.file_name {
            tx.execute(
                "UPDATE download_jobs SET file_name=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        if let Some(v) = &m.temp_path {
            tx.execute(
                "UPDATE download_jobs SET temp_path=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        if let Some(v) = &m.final_path {
            tx.execute(
                "UPDATE download_jobs SET final_path=?2 WHERE id=?1",
                params![id, v],
            )?;
        }
        tx.execute(
            "UPDATE download_jobs SET updated_at=?2 WHERE id=?1",
            params![id, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_priority(&self, id: &str, p: JobPriority) -> Result<()> {
        self.lock().execute(
            "UPDATE download_jobs SET priority=?2, updated_at=?3 WHERE id=?1",
            params![id, p as i64, now_ms()],
        )?;
        Ok(())
    }

    pub fn set_speed_limit(&self, id: &str, bps: Option<u64>) -> Result<()> {
        self.lock().execute(
            "UPDATE download_jobs SET speed_limit_bps=?2, updated_at=?3 WHERE id=?1",
            params![id, bps.map(|v| v as i64), now_ms()],
        )?;
        Ok(())
    }

    pub fn reset_for_restart(&self, id: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE download_jobs SET downloaded_bytes=0, etag=NULL, last_modified=NULL, \
             total_bytes=NULL, accepts_ranges=NULL, updated_at=?2 WHERE id=?1",
            params![id, now_ms()],
        )?;
        Ok(())
    }

    pub fn delete_job(&self, id: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM download_jobs WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn begin_attempt(&self, job_id: &str, start_byte: u64) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO download_attempts (job_id,started_at,start_byte) VALUES (?1,?2,?3)",
            params![job_id, now_ms(), start_byte as i64],
        )?;
        conn.execute(
            "UPDATE download_jobs SET attempt_count=attempt_count+1 WHERE id=?1",
            [job_id],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn end_attempt(
        &self,
        attempt_id: i64,
        end_byte: u64,
        http_status: Option<u16>,
        outcome: &str,
        detail: Option<&str>,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE download_attempts SET ended_at=?2,end_byte=?3,http_status=?4,outcome=?5,detail=?6 WHERE id=?1",
            params![
                attempt_id,
                now_ms(),
                end_byte as i64,
                http_status.map(|s| s as i64),
                outcome,
                detail
            ],
        )?;
        Ok(())
    }

    pub fn count_attempts(&self, job_id: &str) -> Result<i64> {
        Ok(self.lock().query_row(
            "SELECT COUNT(*) FROM download_attempts WHERE job_id=?1",
            [job_id],
            |r| r.get(0),
        )?)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM app_settings WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO app_settings(key,value) VALUES(?1,?2) \
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Consistent online backup into `dest` (which must not be this database).
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        let conn = self.lock();
        let escaped = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub created_at: i64,
}

impl Database {
    /// Record a page visit. A repeat visit to the same URL within one minute updates the
    /// existing entry (title may arrive after the first load event) instead of adding a row.
    pub fn add_history(&self, url: &str, title: &str) -> Result<()> {
        let conn = self.lock();
        let now = now_ms();
        let updated = conn.execute(
            "UPDATE browser_history SET title=CASE WHEN ?2<>'' THEN ?2 ELSE title END, visited_at=?3 \
             WHERE id=(SELECT id FROM browser_history WHERE url=?1 AND visited_at>?4 ORDER BY id DESC LIMIT 1)",
            params![url, title, now, now - 60_000],
        )?;
        if updated == 0 {
            conn.execute(
                "INSERT INTO browser_history (url,title,visited_at) VALUES (?1,?2,?3)",
                params![url, title, now],
            )?;
        }
        Ok(())
    }

    pub fn list_history(&self, limit: u32) -> Result<Vec<HistoryEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id,url,title,visited_at FROM browser_history ORDER BY visited_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            Ok(HistoryEntry {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                visited_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn clear_history(&self) -> Result<()> {
        self.lock().execute("DELETE FROM browser_history", [])?;
        Ok(())
    }

    pub fn delete_history_entry(&self, id: i64) -> Result<()> {
        self.lock()
            .execute("DELETE FROM browser_history WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn add_bookmark(&self, url: &str, title: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO browser_bookmarks (url,title,created_at) VALUES (?1,?2,?3) \
             ON CONFLICT(url) DO UPDATE SET title=excluded.title",
            params![url, title, now_ms()],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&self, url: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM browser_bookmarks WHERE url=?1", [url])?;
        Ok(())
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool> {
        Ok(self.lock().query_row(
            "SELECT EXISTS(SELECT 1 FROM browser_bookmarks WHERE url=?1)",
            [url],
            |r| r.get::<_, i64>(0),
        )? != 0)
    }

    pub fn list_bookmarks(&self) -> Result<Vec<Bookmark>> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT id,url,title,created_at FROM browser_bookmarks ORDER BY created_at DESC, id DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
pub fn new_job(id: String, url: String, file_name: String, dest_dir: String) -> DownloadJob {
    let now = now_ms();
    DownloadJob {
        id,
        url,
        file_name,
        dest_dir,
        final_path: None,
        temp_path: None,
        state: JobState::Pending,
        priority: JobPriority::Normal,
        total_bytes: None,
        downloaded_bytes: 0,
        etag: None,
        last_modified: None,
        mime_type: None,
        accepts_ranges: None,
        error_kind: None,
        error_message: None,
        attempt_count: 0,
        speed_limit_bps: None,
        name_locked: false,
        expected_sha256: None,
        created_at: now,
        updated_at: now,
        completed_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str) -> DownloadJob {
        new_job(
            id.into(),
            "https://x.test/a.bin".into(),
            "a.bin".into(),
            "D:/dl".into(),
        )
    }

    #[test]
    fn migrates_and_reports_version() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), latest_version());
        assert!(db.integrity_check().unwrap());
    }

    #[test]
    fn insert_get_roundtrip() {
        let db = Database::open_in_memory().unwrap();
        let j = job("1");
        db.insert_job(&j).unwrap();
        assert_eq!(db.get_job("1").unwrap().unwrap(), j);
        assert!(db.get_job("missing").unwrap().is_none());
    }

    #[test]
    fn transitions_are_validated_and_persisted() {
        let db = Database::open_in_memory().unwrap();
        db.insert_job(&job("1")).unwrap();
        db.transition("1", JobState::Queued, None).unwrap();
        db.transition("1", JobState::Downloading, None).unwrap();
        let err = db.transition("1", JobState::Completed, None).unwrap_err();
        assert!(matches!(err, StorageError::InvalidTransition { .. }));
        let j = db
            .transition("1", JobState::Failed, Some((ErrorKind::Server, "boom")))
            .unwrap();
        assert_eq!(j.error_kind, Some(ErrorKind::Server));
        let j = db.transition("1", JobState::Queued, None).unwrap();
        assert_eq!(j.error_kind, None, "error cleared on requeue");
    }

    #[test]
    fn survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("pmh.db");
        {
            let db = Database::open(&p).unwrap();
            db.insert_job(&job("1")).unwrap();
            db.transition("1", JobState::Queued, None).unwrap();
            db.update_progress("1", 1234).unwrap();
        }
        let db = Database::open(&p).unwrap();
        let j = db.get_job("1").unwrap().unwrap();
        assert_eq!(j.state, JobState::Queued);
        assert_eq!(j.downloaded_bytes, 1234);
    }

    #[test]
    fn settings_upsert() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_setting("k").unwrap(), None);
        db.set_setting("k", "1").unwrap();
        db.set_setting("k", "2").unwrap();
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn attempts_are_counted() {
        let db = Database::open_in_memory().unwrap();
        db.insert_job(&job("1")).unwrap();
        let a = db.begin_attempt("1", 0).unwrap();
        db.end_attempt(a, 10, Some(200), "ok", None).unwrap();
        assert_eq!(db.count_attempts("1").unwrap(), 1);
        assert_eq!(db.get_job("1").unwrap().unwrap().attempt_count, 1);
    }

    #[test]
    fn backup_produces_openable_copy() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        db.insert_job(&job("1")).unwrap();
        let dest = dir.path().join("backup.db");
        db.backup_to(&dest).unwrap();
        let b = Database::open(&dest).unwrap();
        assert!(b.get_job("1").unwrap().is_some());
    }

    #[test]
    fn live_job_lookup_ignores_failed_and_cancelled() {
        let db = Database::open_in_memory().unwrap();
        db.insert_job(&job("1")).unwrap();
        assert!(db
            .find_live_job_by_url("https://x.test/a.bin")
            .unwrap()
            .is_some());
        db.transition("1", JobState::Cancelled, None).unwrap();
        assert!(db
            .find_live_job_by_url("https://x.test/a.bin")
            .unwrap()
            .is_none());
    }

    #[test]
    fn history_dedupes_rapid_revisits_and_orders_newest_first() {
        let db = Database::open_in_memory().unwrap();
        db.add_history("https://a.test/", "").unwrap();
        db.add_history("https://a.test/", "A title").unwrap();
        db.add_history("https://b.test/", "B").unwrap();
        let h = db.list_history(10).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].url, "https://b.test/");
        assert_eq!(h[1].title, "A title");
        db.delete_history_entry(h[0].id).unwrap();
        assert_eq!(db.list_history(10).unwrap().len(), 1);
        db.clear_history().unwrap();
        assert!(db.list_history(10).unwrap().is_empty());
    }

    #[test]
    fn bookmarks_are_unique_per_url() {
        let db = Database::open_in_memory().unwrap();
        db.add_bookmark("https://a.test/", "Old").unwrap();
        db.add_bookmark("https://a.test/", "New").unwrap();
        let b = db.list_bookmarks().unwrap();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].title, "New");
        assert!(db.is_bookmarked("https://a.test/").unwrap());
        db.remove_bookmark("https://a.test/").unwrap();
        assert!(!db.is_bookmarked("https://a.test/").unwrap());
    }

    #[test]
    fn upgrade_from_v1_keeps_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("old.db");
        {
            // Build a v1 database by hand.
            let conn = rusqlite::Connection::open(&p).unwrap();
            conn.execute_batch(&format!(
                "{}\nPRAGMA user_version=1;",
                crate::migrations::schema_for_test(1)
            ))
            .unwrap();
            conn.execute("INSERT INTO app_settings(key,value) VALUES('k','v')", [])
                .unwrap();
        }
        let db = Database::open(&p).unwrap();
        assert_eq!(db.schema_version().unwrap(), latest_version());
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("v"));
        assert!(db.list_bookmarks().unwrap().is_empty());
    }
}
