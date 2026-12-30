# Changelog

## 0.1.0 (unreleased)

First development version. See docs/roadmap/ROADMAP.md for verification status per platform.

- Download engine (Rust): queue, priorities, concurrency, bandwidth limit, Range/If-Range resume, retry with backoff, crash recovery, atomic publish, SHA-256 check, SSRF-safe networking.
- SQLite storage with versioned migrations (v3), backup and staged restore, consistency check.
- Flutter app for Windows and Android: Home, Browser, Downloads, Library, Studio, Settings; light and dark theme.
- URL intake from typing, clipboard, embedded browser, `pmh://` links (Windows single instance) and the Android share sheet.
- Embedded browser (WebView2 / Android WebView) with tabs, history, bookmarks and media link discovery.
- Source resolver with a generic HTTP adapter; YouTube, Zing MP3 and NhacCuaTui are recognized and reported as not downloadable.
- Media library with tag reading, search, favorites, playlists; audio/video player with queue, shuffle, repeat and position memory.
- Media Studio on Windows using a user-installed FFmpeg.
- Windows tray, close-to-tray, notifications. Android foreground service and MediaStore export (not yet run on a device).
