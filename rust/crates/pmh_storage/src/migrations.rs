use rusqlite::Connection;

/// Ordered, append-only migrations. Index + 1 == schema version
/// stored in `PRAGMA user_version`. Never edit a shipped migration.
const MIGRATIONS: &[&str] = &[
    // v1: downloader core
    r#"
    CREATE TABLE download_jobs (
        id               TEXT PRIMARY KEY,
        url              TEXT NOT NULL,
        file_name        TEXT NOT NULL,
        dest_dir         TEXT NOT NULL,
        final_path       TEXT,
        temp_path        TEXT,
        state            TEXT NOT NULL,
        priority         INTEGER NOT NULL DEFAULT 1,
        total_bytes      INTEGER,
        downloaded_bytes INTEGER NOT NULL DEFAULT 0,
        etag             TEXT,
        last_modified    TEXT,
        mime_type        TEXT,
        accepts_ranges   INTEGER,
        error_kind       TEXT,
        error_message    TEXT,
        attempt_count    INTEGER NOT NULL DEFAULT 0,
        speed_limit_bps  INTEGER,
        name_locked      INTEGER NOT NULL DEFAULT 0,
        expected_sha256  TEXT,
        created_at       INTEGER NOT NULL,
        updated_at       INTEGER NOT NULL,
        completed_at     INTEGER
    );
    CREATE INDEX idx_jobs_state ON download_jobs(state);
    CREATE INDEX idx_jobs_url ON download_jobs(url);

    CREATE TABLE download_attempts (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        job_id      TEXT NOT NULL REFERENCES download_jobs(id) ON DELETE CASCADE,
        started_at  INTEGER NOT NULL,
        ended_at    INTEGER,
        start_byte  INTEGER NOT NULL DEFAULT 0,
        end_byte    INTEGER,
        http_status INTEGER,
        outcome     TEXT,
        detail      TEXT
    );
    CREATE INDEX idx_attempts_job ON download_attempts(job_id);

    CREATE TABLE app_settings (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    "#,
    // v2: embedded browser
    r#"
    CREATE TABLE browser_history (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        url        TEXT NOT NULL,
        title      TEXT NOT NULL DEFAULT '',
        visited_at INTEGER NOT NULL
    );
    CREATE INDEX idx_history_visited ON browser_history(visited_at DESC);

    CREATE TABLE browser_bookmarks (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        url        TEXT NOT NULL UNIQUE,
        title      TEXT NOT NULL DEFAULT '',
        created_at INTEGER NOT NULL
    );
    "#,
    // v3: media library and playlists
    r#"
    CREATE TABLE media_files (
        id             INTEGER PRIMARY KEY AUTOINCREMENT,
        path           TEXT NOT NULL UNIQUE,
        file_name      TEXT NOT NULL,
        media_type     TEXT NOT NULL,
        mime_type      TEXT,
        size_bytes     INTEGER NOT NULL,
        modified_at    INTEGER NOT NULL,
        added_at       INTEGER NOT NULL,
        title          TEXT,
        artist         TEXT,
        album          TEXT,
        duration_ms    INTEGER,
        favorite       INTEGER NOT NULL DEFAULT 0,
        missing        INTEGER NOT NULL DEFAULT 0,
        quick_hash     TEXT,
        position_ms    INTEGER NOT NULL DEFAULT 0,
        last_played_at INTEGER,
        source_url     TEXT
    );
    CREATE INDEX idx_media_type ON media_files(media_type);
    CREATE INDEX idx_media_hash ON media_files(quick_hash);

    CREATE TABLE playlists (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        name       TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE playlist_items (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
        media_id    INTEGER NOT NULL REFERENCES media_files(id) ON DELETE CASCADE,
        position    INTEGER NOT NULL
    );
    CREATE INDEX idx_playlist_items ON playlist_items(playlist_id, position);
    "#,
];

pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64
}

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > latest_version() {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "database schema v{current} is newer than this app supports (v{})",
            latest_version()
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let version = i as i64 + 1;
        if version <= current {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn schema_for_test(version: usize) -> String {
    MIGRATIONS[..version].join("\n")
}
