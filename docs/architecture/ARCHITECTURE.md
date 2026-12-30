# Architecture

PMH is a modular monolith: one Flutter application that embeds one Rust library.
There is no server and no network service other than the sites the user downloads from.

```text
Flutter UI (apps/pmh_app/lib)
  features/home, browser, downloader, library, player, studio, settings
  core/       URL intake, settings, platform actions, formatting
  platform/   windows_host (tray, pmh://, notifications), android_host (share intent, service, MediaStore)
        │  flutter_rust_bridge 2.13 (generated: lib/src/rust, rust/crates/pmh_api/src/frb_generated.rs)
        ▼
rust_lib_pmh_app (rust/crates/pmh_api)  FFI facade: downloader, resolver, browser, library, studio
  pmh_downloader   queue, scheduler, HTTP transfer, resume, recovery
  pmh_resolver     source adapters (generic HTTP, restricted sites)
  pmh_net          SSRF-safe reqwest client, manual redirects, header parsing
  pmh_metadata     file scanning, tag reading (lofty), quick hashes
  pmh_media        FFmpeg CLI processor
  pmh_storage      SQLite (rusqlite, bundled): migrations v1–v3, jobs, history, bookmarks, library, playlists, backup/restore
  pmh_domain       job model and state machine, error kinds, media candidate model, file-name and URL policy
```

Playback uses media_kit (libmpv) directly from Dart; it does not go through Rust.

## Download flow

1. Any input path (typing, clipboard, browser, `pmh://`, Android share) goes to `UrlIntake`, which opens the add dialog.
2. The dialog calls the resolver (`inspect_url`) and shows type, size, resume support, or the reason a link cannot be downloaded.
3. `add_download` validates the URL, inserts the job as `Pending`, then moves it to `Queued`.
4. The scheduler starts jobs by priority, then age, up to the concurrency limit. `Queued → Downloading` is persisted before the task starts.
5. The transfer streams to `<name>.<id>.part`. Progress is stored about once a second, after the bytes are flushed.
6. Completion: size check, optional SHA-256, unique final name reserved with `create_new`, `final_path` stored, `.part` renamed, state `Completed`. The file is then added to the library.
7. On start, `recover()` re-queues interrupted jobs (the partial file on disk is the source of truth) and completes jobs whose crash happened after the rename.

## Resume rules (never append blindly)

A partial file is reused only when the job has a strong ETag or Last-Modified value and the server advertised range support.
The request carries `Range` and `If-Range`. The response must be `206` with a `Content-Range` that starts exactly at the partial size, with an unchanged total.
Anything else (`200`, `416`, bad `Content-Range`, changed size) truncates the file and restarts from byte 0.

## Platform boundary

Dart reaches OS and engine features through small interfaces: `DownloadBackend`, `ResolverBackend`, `BrowserStore`, `LibraryBackend`, `StudioBackend`, `PlayerEngine`, `PlatformActions`, `SettingsBackend`.
Each has a production implementation and a fake used in widget tests.

## Data locations

- Database: `getApplicationSupportDirectory()/pmh.db` (Windows: `%APPDATA%\com.pmh\pmh_app`).
- Downloads: Windows `Downloads\PersonalMediaHub`; Android the app-specific external folder `…/Android/data/com.pmh.pmh_app/files/Downloads`. "Save to device" copies into shared storage through MediaStore.

## Decisions

See [docs/adr](../adr).
