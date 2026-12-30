# Testing

| Layer | Where | What it covers |
|---|---|---|
| Rust unit | `rust/crates/*/src` | state machine, file-name/URL policy, storage, backoff, rate limiter, header parsing |
| Rust integration | `rust/crates/pmh_downloader/tests` | real HTTP against a local axum server: range, no-range, interrupted body, 403/404/429/500, redirects and loops, changed ETag, bad `Content-Range`, lying `Content-Length`, HTML-instead-of-file, SHA-256, pause/resume/cancel, priorities, concurrency, bandwidth cap, duplicates, restart and crash recovery |
| Flutter unit/widget | `apps/pmh_app/test` | tab filtering, URL intake, downloads UI wiring against a fake backend |
| Flutter integration | `apps/pmh_app/integration_test` | UI + bridge + Rust engine + SQLite + disk on Windows, including shutdown and recovery |

Core tests never depend on third-party websites. Site adapters will get separate, scheduled smoke tests.

## Not covered yet

Android runtime behaviour (no emulator or device is available on the development machine), system tray, notifications, and long-soak tests.
