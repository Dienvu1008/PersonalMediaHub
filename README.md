# Personal Media Hub (PMH)

Local-first media downloader, library and player for Windows and Android.
Flutter UI, Rust engine, SQLite storage. No accounts, no cloud, no backend.

> **Status: early development.** See [docs/roadmap/ROADMAP.md](docs/roadmap/ROADMAP.md)
> for what is implemented and what is not. Nothing is marked done unless it is tested.

## What works today

| Area | Status |
|---|---|
| Direct HTTP/HTTPS downloads (queue, concurrency, priorities, speed limit) | Implemented and tested (Rust integration tests, Windows end-to-end test) |
| Pause / resume (HTTP Range, `If-Range`, ETag) / cancel / retry with backoff | Implemented and tested |
| Crash and restart recovery, atomic publish via `.part` file | Implemented and tested |
| SQLite persistence with versioned migrations | Implemented and tested |
| Downloads UI (Active, Queue, Completed, Failed, History) | Implemented, widget-tested, Windows-verified |
| Android build | See [docs/roadmap/ROADMAP.md](docs/roadmap/ROADMAP.md) |
| Browser, resolver/adapters, library, player, media studio | Not implemented yet |

## Repository layout

```text
apps/pmh_app/        Flutter application (Windows + Android)
rust/crates/         Rust workspace: pmh_domain, pmh_storage, pmh_downloader, pmh_api (FFI)
docs/                Architecture, ADRs, testing, development guides
```

## Build and test

See [docs/development/DEVELOPMENT.md](docs/development/DEVELOPMENT.md).

```powershell
cd rust; cargo test --workspace                       # engine tests (local HTTP test server)
cd apps/pmh_app; flutter test                         # widget/unit tests
cd apps/pmh_app; flutter test integration_test -d windows   # Flutter -> Rust -> disk, on Windows
```

## License

Not decided yet. The owner has not chosen a license, so none is granted. See [docs/adr/0008-license.md](docs/adr/0008-license.md).
