import '../../src/rust/api/downloader.dart' as rust;
import '../../src/rust/api/downloader.dart'
    show AddResult, DownloadView;

export '../../src/rust/api/downloader.dart' show AddResult, DownloadState, DownloadView;

/// Boundary between the UI and the Rust engine (fakeable in tests).
abstract class DownloadBackend {
  Stream<List<DownloadView>> watch();
  Future<AddResult> add(String url, String destDir,
      {String? fileName, int priority = 1, bool allowDuplicate = false});
  Future<void> pause(String id);
  Future<void> resume(String id);
  Future<void> cancel(String id);
  Future<void> retry(String id);
  Future<void> remove(String id, {bool deleteFile = false});
  Future<void> setPriority(String id, int priority);
  Future<void> setMaxConcurrent(int n);
  Future<void> setSpeedLimit(int bps);
}

class RustDownloadBackend implements DownloadBackend {
  @override
  Stream<List<DownloadView>> watch() => rust.watchDownloads();

  @override
  Future<AddResult> add(String url, String destDir,
          {String? fileName, int priority = 1, bool allowDuplicate = false}) =>
      rust.addDownload(
        url: url,
        destDir: destDir,
        fileName: fileName,
        priority: priority,
        allowDuplicate: allowDuplicate,
      );

  @override
  Future<void> pause(String id) => rust.pauseDownload(id: id);
  @override
  Future<void> resume(String id) => rust.resumeDownload(id: id);
  @override
  Future<void> cancel(String id) => rust.cancelDownload(id: id);
  @override
  Future<void> retry(String id) => rust.retryDownload(id: id);
  @override
  Future<void> remove(String id, {bool deleteFile = false}) =>
      rust.removeDownload(id: id, deleteFile: deleteFile);
  @override
  Future<void> setPriority(String id, int priority) =>
      rust.setDownloadPriority(id: id, priority: priority);
  @override
  Future<void> setMaxConcurrent(int n) =>
      rust.setMaxConcurrentDownloads(n: n);
  @override
  Future<void> setSpeedLimit(int bps) =>
      rust.setGlobalSpeedLimit(bps: BigInt.from(bps));
}
