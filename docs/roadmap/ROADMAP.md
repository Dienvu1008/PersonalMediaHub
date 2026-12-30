# Roadmap and status

Statuses: **Tested** = implemented and covered by automated tests that pass. **Unverified** = implemented, builds, not exercised on that platform.
**Partial** = part of the feature exists. **Blocked** / **Not implemented** as stated.

Android column: the Android build compiles and packages (debug and release APKs), but no device or emulator was available,
so nothing has been run on Android. Every Android entry is at best *Unverified*.

| Module | Feature | Windows | Android |
|---|---|---|---|
| Downloader | HTTP(S) download, queue, concurrency, priorities, speed limit | Tested | Unverified |
| | Pause / resume (Range + If-Range + ETag), cancel, retry with backoff | Tested | Unverified |
| | Restart and crash recovery, atomic `.part` publish, SHA-256 check | Tested | Unverified |
| | Error categories (network, server, 403/404/429, storage, invalid media) | Tested | Unverified |
| | Disk-space check, duplicate detection, file-name sanitizing | Tested | Unverified |
| | Tray, close-to-tray, completion notifications | Smoke-tested (launch, single instance) | n/a |
| | Foreground service + progress notification | n/a | Unverified |
| | Copy to shared storage (MediaStore) | n/a | Unverified |
| | Segment/manifest (HLS/DASH) downloading | Not implemented | Not implemented |
| URL intake | Manual, clipboard, embedded browser | Tested | Unverified |
| | `pmh://` scheme + single instance hand-off | Smoke-tested | Unverified (VIEW intent filter) |
| | Android share sheet | n/a | Unverified |
| Browser | WebView tabs, history, bookmarks, media link discovery | Tested (WebView2) | Unverified |
| Resolver | Generic HTTP adapter, adapter fallback/disable | Tested | Unverified |
| | YouTube / Zing MP3 / NhacCuaTui: metadata only, download unsupported by design | Tested (rules); live sites not tested | Unverified |
| | YouTube embedded player | Not implemented | Not implemented |
| Library | Scan, tags, search/sort/filter, favorites, duplicates (backend), delete with confirm, import | Tested (backend + widget) | Unverified |
| | Duplicate finder UI, thumbnails for video | Not implemented | Not implemented |
| Player | Audio/video, queue, shuffle, repeat, seek, volume, speed, position memory, sidecar subtitles | Tested (audio); video unverified | Unverified |
| | Background audio, lock-screen / media-session controls | n/a | Not implemented |
| Playlists | Create, rename, delete, add, remove, reorder, play | Tested (backend); UI partly | Unverified |
| Media Studio | Inspect, extract audio, fast/precise cut, split, fades, convert, batch, join, tags, thumbnail | Tested (with FFmpeg installed by user) | **Blocked** (no FFmpeg for Android) |
| Storage | Migrations, consistency check, orphan cleanup, backup, staged restore | Tested (Rust) | Unverified |
| Release | Windows portable zip, Android release APKs | Built | Built, signed with the **debug key** |

## Next steps, by impact

1. Run on a real Android device: downloads under the foreground service, share intent, MediaStore export, WebView, playback.
2. Android release signing (needs a keystore from the owner) and a store-ready app id.
3. Android background audio + media session (replace `MainActivity` base with `AudioServiceActivity` or a Media3 service).
4. Choose a license (ADR 0008), then decide on bundling FFmpeg.
5. HLS/DASH download for non-DRM sources that permit it.
6. YouTube official embedded player view; duplicate-finder UI; video thumbnails in the library.
7. Windows installer (MSIX) and code signing.
