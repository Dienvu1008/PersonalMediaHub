# ADR 0006: Media Studio through the FFmpeg command-line tools

Status: accepted for Windows; Android blocked.

Decision: `pmh_media` runs `ffmpeg`/`ffprobe` as child processes with explicit argument lists (no shell), `-n` (never overwrite) and `-nostdin`.
Outputs always get a new unique name; a failed run deletes only its own partial output.

Why the CLI and not linked libraries: no FFmpeg C build or bindings to maintain, the user can update FFmpeg on their own, and the licensing question stays open (see ADR 0008).
PMH does not bundle FFmpeg. On Windows it looks in the configured folder, then next to `pmh_app.exe`, then on PATH. `winget install Gyan.FFmpeg.Essentials` (GPL-3.0 build) was used for verification.

Modes: Fast cut = input seek + stream copy (instant, keyframe-accurate). Precise cut = re-encode (exact, supports fades).
Join always re-encodes through the `concat` filter, so inputs with different codecs work.

Android: blocked. ffmpeg-kit, the usual packaging, was retired in 2025 and PMH does not build its own FFmpeg for Android. The Studio screen states this and the rest of the app is unaffected.

Tests: `rust/crates/pmh_media/tests` generate media with FFmpeg's `lavfi` sources. With `PMH_REQUIRE_FFMPEG=1` (set in CI) a missing FFmpeg fails the run instead of skipping.
