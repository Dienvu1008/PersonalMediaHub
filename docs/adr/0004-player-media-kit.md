# ADR 0004: Audio/video playback with media_kit (libmpv)

Status: accepted.

Decision: `media_kit` 1.2 with `media_kit_libs_video` plays both audio and video from local files on Windows and Android.
Queue, shuffle, repeat and position memory live in Dart (`PlayerController`) behind a small `PlayerEngine` interface, so the logic is unit-tested with a fake engine.

Verified on Windows: a generated WAV plays, seeks, pauses and its position is saved to SQLite (integration test).

Finding: if a `VideoController` is attached to the player while no `Video` widget is shown, libmpv commands (`open`, `setVolume`) never complete on Windows.
The engine therefore creates the video output only when the first video file is opened.

Not done: Android background audio, lock-screen controls and media-session integration (`audio_service` was evaluated but not wired; it requires replacing the custom `MainActivity`).
Playback currently stops being guaranteed when Android suspends the app.
