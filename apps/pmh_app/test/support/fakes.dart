import 'dart:async';
import 'dart:typed_data';

import 'package:pmh_app/features/library/library_service.dart';
import 'package:pmh_app/features/player/player_controller.dart';

MediaItem fakeItem(int id,
        {int positionMs = 0, int? durationMs, bool missing = false, String type = 'audio', String? title, String? artist}) =>
    MediaItem(
      id: id,
      path: '/m/$id.mp3',
      fileName: '$id.mp3',
      mediaType: type,
      sizeBytes: BigInt.from(100),
      addedAtMs: 1,
      favorite: false,
      missing: missing,
      positionMs: BigInt.from(positionMs),
      durationMs: durationMs == null ? null : BigInt.from(durationMs),
      title: title,
      artist: artist,
    );

class FakeEngine extends PlayerEngine {
  final pos = StreamController<Duration>.broadcast();
  final dur = StreamController<Duration>.broadcast();
  final playingC = StreamController<bool>.broadcast();
  final completedC = StreamController<bool>.broadcast();
  final errorsC = StreamController<String>.broadcast();
  final opened = <String>[];
  final starts = <Duration>[];
  final seeks = <Duration>[];
  double volume = 1;
  double rate = 1;
  bool isPlaying = false;

  @override
  Stream<Duration> get position => pos.stream;
  @override
  Stream<Duration> get duration => dur.stream;
  @override
  Stream<bool> get playing => playingC.stream;
  @override
  Stream<bool> get completed => completedC.stream;
  @override
  Stream<String> get errors => errorsC.stream;

  @override
  Future<void> open(String path, {Duration start = Duration.zero, bool play = true}) async {
    opened.add(path);
    starts.add(start);
    isPlaying = play;
    playingC.add(play);
  }

  @override
  Future<void> play() async {
    isPlaying = true;
    playingC.add(true);
  }

  @override
  Future<void> pause() async {
    isPlaying = false;
    playingC.add(false);
  }

  @override
  Future<void> seek(Duration to) async => seeks.add(to);
  @override
  Future<void> setVolume(double v) async => volume = v;
  @override
  Future<void> setRate(double r) async => rate = r;
  @override
  Future<void> stop() async => isPlaying = false;
  @override
  Future<void> dispose() async {}
}

/// In-memory library used by widget tests.
class FakeLibraryBackend implements LibraryBackend {
  final items = <MediaItem>[];
  final saved = <(int, int)>[];
  final favorites = <int, bool>{};
  final playlistsData = <int, String>{};
  final playlistItems = <int, List<int>>{};
  int _nextPlaylist = 1;

  @override
  Future<List<MediaItem>> query({String? mediaType, String? search, bool favoritesOnly = false, LibrarySort sort = LibrarySort.dateAdded, bool descending = true}) async {
    final s = search?.trim().toLowerCase() ?? '';
    return items
        .where((m) => mediaType == null || m.mediaType == mediaType)
        .where((m) => s.isEmpty || m.fileName.toLowerCase().contains(s) || (m.title ?? '').toLowerCase().contains(s))
        .where((m) => !favoritesOnly || (favorites[m.id] ?? m.favorite))
        .toList();
  }

  @override
  Future<void> savePosition(int id, int positionMs, int? durationMs) async => saved.add((id, positionMs));
  @override
  Future<void> setFavorite(int id, bool favorite) async => favorites[id] = favorite;
  @override
  Future<Uint8List?> coverArt(int id) async => null;
  @override
  Future<ScanSummary> scanFolder(String dir, {bool recursive = true}) async => ScanSummary(indexed: items.length, markedMissing: 0, errors: 0);
  @override
  Future<MediaItem> indexFile(String path, {String? sourceUrl}) async => items.isEmpty ? fakeItem(1) : items.first;
  @override
  Future<void> deleteMedia(int id, {bool deleteFile = false}) async => items.removeWhere((m) => m.id == id);
  @override
  Future<List<List<MediaItem>>> duplicates() async => [];
  @override
  Future<List<PlaylistView>> playlists() async => [
        for (final e in playlistsData.entries) PlaylistView(id: e.key, name: e.value, itemCount: playlistItems[e.key]?.length ?? 0),
      ];
  @override
  Future<int> createPlaylist(String name) async {
    if (playlistsData.containsValue(name)) throw Exception('A playlist with this name already exists');
    final id = _nextPlaylist++;
    playlistsData[id] = name;
    return id;
  }

  @override
  Future<void> renamePlaylist(int id, String name) async => playlistsData[id] = name;
  @override
  Future<void> deletePlaylist(int id) async => playlistsData.remove(id);
  @override
  Future<void> addToPlaylist(int playlistId, int mediaId) async => (playlistItems[playlistId] ??= []).add(mediaId);
  @override
  Future<void> removePlaylistItem(int itemId) async {}
  @override
  Future<void> movePlaylistItem(int playlistId, int itemId, int newIndex) async {}
  @override
  Future<List<PlaylistEntry>> playlistEntries(int playlistId) async => [
        for (final (i, id) in (playlistItems[playlistId] ?? const <int>[]).indexed)
          PlaylistEntry(itemId: i + 1, media: items.firstWhere((m) => m.id == id)),
      ];
  @override
  Future<StorageReport> checkStorage(String downloadDir) async => StorageReport(
        databaseOk: true,
        schemaVersion: 3,
        missingDownloadFiles: 0,
        missingLibraryFiles: 0,
        orphanedPartFiles: const [],
        orphanedBytes: BigInt.zero,
      );
  @override
  Future<int> cleanOrphanedParts(String downloadDir) async => 0;
  @override
  Future<void> backupDatabase(String destPath) async {}
  @override
  Future<void> scheduleRestore(String backupPath) async {}
}
