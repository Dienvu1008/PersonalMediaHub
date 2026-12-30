# ADR 0001: Flutter + Rust through flutter_rust_bridge

Status: accepted (validated on Windows; Android validation tracked in the roadmap).

Context: the engine needs reliable streaming I/O, SQLite, and testability without a UI.

Decision: Rust crates hold all download logic. `flutter_rust_bridge` 2.13 with cargokit builds and loads the library.
The FFI crate (`rust/crates/pmh_api`, library name `rust_lib_pmh_app`) lives in the shared Rust workspace instead of inside the Flutter app,
so `cargo test --workspace` covers everything. The Windows CMake path and the Android `manifestDir` in `rust_builder` point at it.

Consequences: `flutter_rust_bridge_codegen generate` must be re-run after API changes (CI checks for drift). Long-running work is `async` so it runs on the bridge's Tokio runtime.
