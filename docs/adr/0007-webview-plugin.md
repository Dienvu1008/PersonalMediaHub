# ADR 0007: Embedded browser with flutter_inappwebview 6.2 (beta)

Status: accepted, with risk.

`flutter_inappwebview` provides one Dart API over WebView2 (Windows) and Android WebView.
The stable 6.1.5 (October 2024) fails to build with the current Android Gradle Plugin (`getDefaultProguardFile('proguard-android.txt')` is no longer supported).
6.2.0-beta.3 (February 2026) builds on both platforms and passes the Windows WebView2 integration test, so PMH pins it.

Risk: it is a pre-release. Move to the first stable 6.2 release when it ships.

Media discovery runs a read-only DOM script after each page load (audio/video elements, file-like links, `og:video`/`og:audio`).
Nothing found this way is treated as downloadable until the resolver inspects it.
Downloads started by a page are cancelled in the WebView and handed to the PMH download engine.
Non-http(s) navigations (`intent:`, `file:`, `javascript:`) are blocked.

Second risk: the Windows plugin includes `<experimental/coroutine>`. MSVC 14.52 (GitHub runners) rejects it unless `_SILENCE_EXPERIMENTAL_COROUTINE_DEPRECATION_WARNINGS` is defined, which `windows/CMakeLists.txt` now does. Microsoft states the header will be removed, so a future MSVC can break the Windows build until the plugin is updated.
