import 'package:flutter/foundation.dart';

import '../../src/rust/api/library.dart' as rust;
import '../../src/rust/api/library.dart'
    show LibrarySort, MediaItem, PlaylistEntry, PlaylistView, ScanSummary, StorageReport;

export '../../src/rust/api/library.dart'
    show LibrarySort, MediaItem, PlaylistEntry, PlaylistView, ScanSummary, StorageReport;

/// Boundary to the Rust media library (fakeable in tests).
abstract class LibraryBackend {
  Future<List<MediaItem>> query({
    String? mediaType,
    String? search,
    bool favoritesOnly = false,
    LibrarySort sort = LibrarySort.dateAdded,
    bool descending = true,
  });
  Future<ScanSummary> scanFolder(String dir, {bool recursive = true});
  Future<MediaItem> indexFile(String path, {String? sourceUrl});
  Future<void> setFavorite(int id, bool favorite);
  Future<void> savePosition(int id, int positionMs, int? durationMs);
  Future<void> deleteMedia(int id, {bool deleteFile = false});
  Future<Uint8List?> coverArt(int id);
  Future<List<List<MediaItem>>> duplicates();

  Future<List<PlaylistView>> playlists();
  Future<int> createPlaylist(String name);
  Future<void> renamePlaylist(int id, String name);
  Future<void> deletePlaylist(int id);
  Future<void> addToPlaylist(int playlistId, int mediaId);
  Future<void> removePlaylistItem(int itemId);
  Future<void> movePlaylistItem(int playlistId, int itemId, int newIndex);
  Future<List<PlaylistEntry>> playlistEntries(int playlistId);

  Future<StorageReport> checkStorage(String downloadDir);
  Future<int> cleanOrphanedParts(String downloadDir);
  Future<void> backupDatabase(String destPath);
  Future<void> scheduleRestore(String backupPath);
}

class RustLibraryBackend implements LibraryBackend {
  @override
  Future<List<MediaItem>> query({
    String? mediaType,
    String? search,
    bool favoritesOnly = false,
    LibrarySort sort = LibrarySort.dateAdded,
    bool descending = true,
  }) =>
      rust.queryLibrary(
        q: rust.LibraryQuery(
          mediaType: mediaType,
          search: search,
          favoritesOnly: favoritesOnly,
          includeMissing: false,
          sort: sort,
          descending: descending,
        ),
      );

  @override
  Future<ScanSummary> scanFolder(String dir, {bool recursive = true}) =>
      rust.scanFolder(dir: dir, recursive: recursive);
  @override
  Future<MediaItem> indexFile(String path, {String? sourceUrl}) =>
      rust.indexFile(path: path, sourceUrl: sourceUrl);
  @override
  Future<void> setFavorite(int id, bool favorite) => rust.setFavorite(id: id, favorite: favorite);
  @override
  Future<void> savePosition(int id, int positionMs, int? durationMs) => rust.savePlaybackPosition(
        id: id,
        positionMs: BigInt.from(positionMs),
        durationMs: durationMs == null ? null : BigInt.from(durationMs),
      );
  @override
  Future<void> deleteMedia(int id, {bool deleteFile = false}) =>
      rust.deleteMedia(id: id, deleteFile: deleteFile);
  @override
  Future<Uint8List?> coverArt(int id) => rust.getCoverArt(id: id);
  @override
  Future<List<List<MediaItem>>> duplicates() => rust.findDuplicates();
  @override
  Future<List<PlaylistView>> playlists() => rust.listPlaylists();
  @override
  Future<int> createPlaylist(String name) => rust.createPlaylist(name: name);
  @override
  Future<void> renamePlaylist(int id, String name) => rust.renamePlaylist(id: id, name: name);
  @override
  Future<void> deletePlaylist(int id) => rust.deletePlaylist(id: id);
  @override
  Future<void> addToPlaylist(int playlistId, int mediaId) =>
      rust.addToPlaylist(playlistId: playlistId, mediaId: mediaId);
  @override
  Future<void> removePlaylistItem(int itemId) => rust.removePlaylistItem(itemId: itemId);
  @override
  Future<void> movePlaylistItem(int playlistId, int itemId, int newIndex) =>
      rust.movePlaylistItem(playlistId: playlistId, itemId: itemId, newIndex: newIndex);
  @override
  Future<List<PlaylistEntry>> playlistEntries(int playlistId) =>
      rust.playlistEntries(playlistId: playlistId);
  @override
  Future<StorageReport> checkStorage(String downloadDir) => rust.checkStorage(downloadDir: downloadDir);
  @override
  Future<int> cleanOrphanedParts(String downloadDir) =>
      rust.cleanOrphanedParts(downloadDir: downloadDir);
  @override
  Future<void> backupDatabase(String destPath) => rust.backupDatabase(destPath: destPath);
  @override
  Future<void> scheduleRestore(String backupPath) => rust.scheduleRestore(backupPath: backupPath);
}

/// Library facade for the UI: a change counter that pages watch to re-query.
class LibraryService extends ChangeNotifier {
  LibraryService(this.backend);

  final LibraryBackend backend;
  int _version = 0;
  int get version => _version;

  void markChanged() {
    _version++;
    notifyListeners();
  }

  Future<MediaItem?> indexCompleted(String path, {String? sourceUrl}) async {
    try {
      final m = await backend.indexFile(path, sourceUrl: sourceUrl);
      markChanged();
      return m;
    } catch (_) {
      return null; // not a readable file; the download list still shows it
    }
  }

  Future<ScanSummary> scan(String dir, {bool recursive = true}) async {
    final r = await backend.scanFolder(dir, recursive: recursive);
    markChanged();
    return r;
  }

  Future<void> setFavorite(MediaItem m, bool fav) async {
    await backend.setFavorite(m.id, fav);
    markChanged();
  }

  Future<void> delete(MediaItem m, {required bool deleteFile}) async {
    await backend.deleteMedia(m.id, deleteFile: deleteFile);
    markChanged();
  }
}
