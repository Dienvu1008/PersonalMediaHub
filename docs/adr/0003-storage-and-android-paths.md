# ADR 0003: SQLite storage, opaque paths, Android download location

Status: accepted for the downloader MVP; revisit with the media library.

- SQLite via `rusqlite` (bundled), WAL, `PRAGMA user_version` migrations that are append-only.
- Job paths are opaque strings so the model can later carry Android `content://` URIs.
- Android MVP: Rust writes to the app-specific external directory (`getExternalFilesDir`), which needs no permission and works with plain file I/O.
  Publishing into shared storage (MediaStore / Storage Access Framework) is a separate step done by Kotlin after completion. It is not implemented yet.
- Completed jobs whose file disappeared are reported by recovery, never deleted or silently changed.
