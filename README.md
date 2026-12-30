# Personal Media Hub (PMH)

Local-first media downloader, browser, library, player and editor for Windows and Android.
Flutter UI, Rust engine, SQLite storage. No accounts, no cloud, no backend.

> **Status: early development (0.1.0).** Windows features are covered by automated end-to-end tests.
> The Android build compiles and packages but has **not been run on a device yet**.
> Per-feature status: [docs/roadmap/ROADMAP.md](docs/roadmap/ROADMAP.md).

## Features

- **Downloads**: queue, priorities, parallel downloads, speed limit, pause/resume with HTTP Range, retry, recovery after restart or crash.
- **Getting links in**: type or paste a link, use the built-in browser, open `pmh://add?url=…` links, or share from another Android app.
- **Browser**: tabs, history, bookmarks, and a list of media links found on the page.
- **Library and player**: music, videos, images and other files; search, favorites, playlists; queue, shuffle, repeat, speed, resume position.
- **Media Studio** (Windows, needs FFmpeg): extract audio, trim (fast or precise, with fades), split, convert, join, edit tags, thumbnails. Originals are never changed.
- **Storage tools**: consistency check, leftover cleanup, backup and restore.

PMH downloads only what a server openly serves. It does not bypass DRM, sign-in, paywalls or site download restrictions.
YouTube, Zing MP3 and NhacCuaTui links are recognized and explained, not downloaded ([ADR 0005](docs/adr/0005-site-adapters.md)).

## Repository layout

```text
apps/pmh_app/        Flutter application (Windows + Android)
rust/crates/         pmh_domain, pmh_storage, pmh_net, pmh_downloader, pmh_resolver, pmh_metadata, pmh_media, pmh_api (FFI)
docs/                architecture, ADRs, roadmap, testing, development
scripts/             Windows smoke test and packaging
```

## Build and test

See [docs/development/DEVELOPMENT.md](docs/development/DEVELOPMENT.md) and [docs/testing/TESTING.md](docs/testing/TESTING.md).

```powershell
cd rust; cargo test --workspace                                        # engine tests (local test servers, real FFmpeg)
cd apps/pmh_app; flutter test test                                     # unit and widget tests
cd apps/pmh_app; flutter test integration_test/app_download_test.dart -d windows   # end-to-end on Windows
```

## License

Not decided. No license is granted yet. See [docs/adr/0008-license.md](docs/adr/0008-license.md).
