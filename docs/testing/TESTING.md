# Testing

| Layer | Where | Count | What it covers |
|---|---|---|---|
| Rust unit | `rust/crates/*/src` | 64 | state machine, file-name/URL policy, SQLite storage/migrations/restore, library queries, playlists, backoff, rate limiter, header parsing, HTML metadata, FFmpeg argument building |
| Rust downloader integration | `pmh_downloader/tests` | 26 | local axum server: Range and no-Range, interrupted body, 403/404/429/500, redirects and loops, changed ETag, bad `Content-Range`, short body, HTML instead of file, SHA-256, pause/resume/cancel, priorities, concurrency, bandwidth cap, duplicates, restart and crash recovery |
| Rust resolver integration | `pmh_resolver/tests` | 11 | direct media, Content-Disposition, redirects, pages vs files, 403, SSRF rejection, adapter fallback and disabling, restricted-site rules |
| Rust FFmpeg integration | `pmh_media/tests` | 6 | inspect, extract, fast/precise trim, split, join across codecs, convert, tags, thumbnail, with real FFmpeg |
| Flutter unit/widget | `apps/pmh_app/test` | 29 | URL intake, address bar normalization, media-hit parsing, timecodes, player queue logic, downloads/add-dialog/library UI with fakes |
| Windows end-to-end | `apps/pmh_app/integration_test/app_download_test.dart` | 8 | UI + bridge + Rust + SQLite + disk: download, pause/resume, cancel, restart recovery, WebView2 page + media scan, WAV playback with libmpv + position saved, Media Studio via FFmpeg |
| Windows smoke | `scripts/smoke_windows.ps1` | 5 checks | app stays up, window title, `pmh://` registered, second instance hands off its link and exits |

Core tests never use third-party websites. YouTube/Zing MP3/NhacCuaTui behaviour is tested against rules and a local server, not the live sites.

FFmpeg tests: with `PMH_REQUIRE_FFMPEG=1` (set in CI) a missing FFmpeg fails the run. Without it they print a warning and do not run.
Set `PMH_FFMPEG_DIR` to point at a specific FFmpeg folder.

## Not covered

- Anything on Android at runtime: no emulator or device was available. Android is verified only to compile and package.
- Windows tray menu clicks and toast notifications (manual only).
- Video playback (audio playback is tested).
- Long-running soak tests and very large files.
