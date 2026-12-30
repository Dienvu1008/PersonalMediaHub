//! Database backup restore: a validated backup is staged next to the live database and swapped in
//! on the next start, before the database is opened. The previous database is kept.

use crate::{Database, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

pub fn pending_restore_path(live: &Path) -> PathBuf {
    let mut name = live
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".restore-pending");
    live.with_file_name(name)
}

impl Database {
    /// Opens `path` read-only and reports `(integrity_ok_and_is_pmh_db, schema_version)`.
    pub fn open_read_only_check(path: &Path) -> Result<(bool, i64)> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let has_jobs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='download_jobs'",
            [],
            |r| r.get(0),
        )?;
        Ok((integrity == "ok" && has_jobs == 1, version))
    }
}

/// If a staged restore exists, swap it in. Returns `true` when a restore was applied.
/// Must run before the database is opened.
pub fn apply_pending_restore(live: &Path) -> std::io::Result<bool> {
    let pending = pending_restore_path(live);
    if !pending.exists() {
        return Ok(false);
    }
    // Re-validate: the file may have been tampered with or truncated since staging.
    match Database::open_read_only_check(&pending) {
        Ok((true, v)) if v <= crate::latest_version() => {}
        _ => {
            let mut bad = pending.clone().into_os_string();
            bad.push(".rejected");
            std::fs::rename(&pending, PathBuf::from(bad))?;
            return Ok(false);
        }
    }
    let stamp = crate::now_ms();
    for suffix in ["", "-wal", "-shm"] {
        let mut from = live.as_os_str().to_os_string();
        from.push(suffix);
        let from = PathBuf::from(from);
        if from.exists() {
            let mut to = live.as_os_str().to_os_string();
            to.push(format!(".before-restore-{stamp}{suffix}"));
            std::fs::rename(&from, PathBuf::from(to))?;
        }
    }
    std::fs::rename(&pending, live)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::new_job;

    #[test]
    fn restore_swaps_database_and_keeps_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("pmh.db");
        let backup = dir.path().join("backup.db");
        {
            let db = Database::open(&live).unwrap();
            db.insert_job(&new_job(
                "old".into(),
                "https://x.test/a".into(),
                "a".into(),
                "d".into(),
            ))
            .unwrap();
            db.backup_to(&backup).unwrap();
            db.insert_job(&new_job(
                "newer".into(),
                "https://x.test/b".into(),
                "b".into(),
                "d".into(),
            ))
            .unwrap();
        }
        std::fs::copy(&backup, pending_restore_path(&live)).unwrap();
        assert!(apply_pending_restore(&live).unwrap());
        let db = Database::open(&live).unwrap();
        assert!(db.get_job("old").unwrap().is_some());
        assert!(
            db.get_job("newer").unwrap().is_none(),
            "post-backup data is gone after restore"
        );
        let kept = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains("before-restore"));
        assert!(kept, "previous database must be preserved");
        assert!(!pending_restore_path(&live).exists());
    }

    #[test]
    fn invalid_pending_file_is_rejected_not_applied() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("pmh.db");
        {
            Database::open(&live).unwrap();
        }
        std::fs::write(pending_restore_path(&live), b"definitely not sqlite").unwrap();
        assert!(!apply_pending_restore(&live).unwrap());
        assert!(Database::open(&live).is_ok(), "live database untouched");
    }

    #[test]
    fn no_pending_file_is_a_no_op() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!apply_pending_restore(&dir.path().join("pmh.db")).unwrap());
    }
}
