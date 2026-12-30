# Development

## Toolchain (verified on the development machine)

Flutter 3.47 / Dart 3.13, Rust 1.98 (targets `x86_64-pc-windows-msvc` plus three Android ABIs), `flutter_rust_bridge_codegen` 2.13,
Visual Studio 2026 C++ workload, Android SDK 36 with NDK 28, JDK 21 (Android Studio JBR).
Optional: FFmpeg on PATH for Media Studio and its tests (`winget install Gyan.FFmpeg.Essentials`).

## Commands

```powershell
# Rust
cd rust
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
$env:PMH_REQUIRE_FFMPEG = '1'; cargo test --workspace

# Regenerate the Dart bindings after changing rust/crates/pmh_api/src/api
cd apps/pmh_app
flutter_rust_bridge_codegen generate

# Flutter
flutter analyze
flutter test test
flutter test integration_test/app_download_test.dart -d windows
flutter run -d windows

# Release
flutter build windows --release
powershell -File ..\..\scripts\package_windows.ps1            # -> dist\PersonalMediaHub-<version>-windows-x64.zip
$env:JAVA_HOME = 'C:\Program Files\Android\Android Studio\jbr'
flutter build apk --release --split-per-abi                   # -> build\app\outputs\flutter-apk\app-*-release.apk
powershell -File ..\..\scripts\smoke_windows.ps1 -Exe build\windows\x64\runner\Release\pmh_app.exe
```

## Gotchas

- The first Windows or Android build compiles the whole Rust dependency tree (several minutes). Later builds are incremental.
- `android/gradle.properties` sets `kotlin.incremental=false` (the pub cache on C: and the project on D: break Kotlin's incremental cache) and caps Gradle at 3 GB, because 8 GB exhausted the paging file on this machine.
- Gradle needs `JAVA_HOME` pointing at a JDK 17+ when run directly.
- `apps/pmh_app/rust/` is a stale leftover of the bridge template and is git-ignored. The real crate is `rust/crates/pmh_api`.
- Close running `pmh_app.exe` instances before building or running integration tests: a running instance locks the executable, and a second instance hands its arguments to the first and exits.
- Android release APKs are signed with the debug key until the owner provides a keystore (`android/key.properties`, git-ignored).
