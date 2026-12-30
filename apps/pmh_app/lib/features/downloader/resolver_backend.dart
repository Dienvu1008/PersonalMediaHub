import '../../src/rust/api/resolver.dart' as rust;
import '../../src/rust/api/resolver.dart' show CandidateView;

export '../../src/rust/api/resolver.dart'
    show CandidateView, DownloadSupport, FormatView, MediaKind, PlaybackSupport;

/// Boundary between the UI and the Rust source resolver (fakeable in tests).
abstract class ResolverBackend {
  /// Throws a [String]-carrying exception with a user-readable message on failure.
  Future<CandidateView> inspect(String url);
}

class RustResolverBackend implements ResolverBackend {
  @override
  Future<CandidateView> inspect(String url) => rust.inspectUrl(url: url);
}
