# Architecture

PMH is a modular monolith: one Flutter application that embeds one Rust library.
There is no server and no network service other than the sites the user downloads from.

```text
Flutter UI (apps/pmh_app/lib)
  features/downloader, home, settings      widgets + ChangeNotifier controllers
  core/                                    URL intake, settings, platform actions
        │  flutter_rust_bridge (generated, lib/src/rust)
        ▼
rust_lib_pmh_app  (rust/crates/pmh_api)    thin FFI facade, process-wide engine
  pmh_downloader   queue, scheduler, HTTP transfer, resume, recovery
  pmh_storage      SQLite (rusqlite, bundled), migrations, job repository
  pmh_domain       job model, state machine, error kinds, file-name + URL policy
```

## Download flow

1. UI → `add_download(url, dir)` → URL validated (`pmh_domain::url_policy`), job inserted as `Pending`, moved to `Queued`.
2. Scheduler starts jobs by priority then age, up to the concurrency limit; `Queued → Downloading` is persisted before the task spawns.
3. Transfer streams to `<name>.<id>.part`. Progress is persisted about once a second; bytes are flushed before the number is stored.
4. On completion: size check, optional SHA-256 check, unique final name reserved with `create_new`, `final_path` stored, `.part` renamed, state `Completed`.
5. On restart `recover()` re-queues interrupted jobs (the partial file on disk is the source of truth for progress) and completes jobs whose crash happened after the rename.

## Resume rules (never append blindly)

A partial file is reused only when the job has a strong ETag or a Last-Modified value and the server previously advertised range support.
The request carries `Range` and `If-Range`. The response must be `206` with a `Content-Range` starting exactly at the partial size and an unchanged total.
Anything else (`200`, `416`, bad `Content-Range`, changed size) truncates the file and restarts from byte 0.

## Platform boundary

Dart code reaches OS features through small interfaces (`PlatformActions`, `DownloadBackend`, `SettingsBackend`).
Android-specific work (share intent, foreground service, MediaStore) will live behind the same style of interface; see the roadmap for status.

## Decisions

See [docs/adr](../adr).
