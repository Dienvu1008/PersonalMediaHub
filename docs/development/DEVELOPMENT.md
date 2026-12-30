# Development

## Toolchain (verified on the development machine)

Flutter 3.47 / Dart 3.13, Rust 1.98 (targets `x86_64-pc-windows-msvc`, three Android ABIs), `cargo-ndk`, `flutter_rust_bridge_codegen` 2.13,
Visual Studio 2026 C++ workload, Android SDK 36 with NDK 28, JDK 21 (Android Studio JBR).

## Commands

```powershell
# Rust
cd rust
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace

# Regenerate the Dart bindings after changing rust/crates/pmh_api/src/api
cd apps/pmh_app
flutter_rust_bridge_codegen generate

# Flutter
flutter analyze
flutter test
flutter test integration_test/app_download_test.dart -d windows
flutter run -d windows
flutter build apk --debug --target-platform android-arm64
```

## Gotchas

- The first Windows or Android build compiles the whole Rust dependency tree (several minutes). Later builds are incremental.
- `apps/pmh_app/android/gradle.properties` sets `kotlin.incremental=false`: the pub cache (C:) and project (D:) are on different drives and Kotlin's incremental cache fails across drive roots.
- `apps/pmh_app/rust/` is a stale leftover of the bridge template and is git-ignored. The real crate is `rust/crates/pmh_api`.
