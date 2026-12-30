import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../../app/services.dart';
import 'library_service.dart';
import 'media_widgets.dart';
import 'playlists_tab.dart';

const _tabs = [
  ('Music', 'audio', Icons.audiotrack),
  ('Videos', 'video', Icons.movie),
  ('Images', 'image', Icons.image),
  ('Files', 'other', Icons.insert_drive_file),
];

class LibraryPage extends StatefulWidget {
  const LibraryPage({super.key});

  @override
  State<LibraryPage> createState() => _LibraryPageState();
}

class _LibraryPageState extends State<LibraryPage> with SingleTickerProviderStateMixin {
  late final TabController _tab = TabController(length: _tabs.length + 1, vsync: this);
  final _search = TextEditingController();
  String _query = '';
  bool _favOnly = false;
  LibrarySort _sort = LibrarySort.dateAdded;
  bool _desc = true;
  bool _scanning = false;

  @override
  void dispose() {
    _tab.dispose();
    _search.dispose();
    super.dispose();
  }

  Future<void> _rescan(AppServices s) async {
    setState(() => _scanning = true);
    try {
      final r = await s.library.scan(s.settings.downloadDir);
      if (!mounted) return;
      _toast('Scan finished: ${r.indexed} files'
          '${r.markedMissing > 0 ? ', ${r.markedMissing} missing' : ''}.');
    } catch (e) {
      if (mounted) _toast('Scan failed: $e');
    } finally {
      if (mounted) setState(() => _scanning = false);
    }
  }

  Future<void> _import(AppServices s) async {
    try {
      if (Platform.isWindows) {
        final uri = await FilePicker.pickDirectory(dialogTitle: 'Add a folder to the library');
        if (uri == null) return;
        setState(() => _scanning = true);
        final r = await s.library.scan(uri.toFilePath());
        if (mounted) _toast('Added ${r.indexed} files from the folder.');
      } else {
        // Android: copy picked files into app storage, then index the copies.
        final picked = await FilePicker.pickFiles(type: FileType.media);
        if (picked.isEmpty) return;
        setState(() => _scanning = true);
        final dir = Directory(p.join(s.settings.downloadDir, 'Imported'));
        await dir.create(recursive: true);
        var n = 0;
        for (final f in picked) {
          final src = f.path;
          if (src == null) continue;
          var dest = p.join(dir.path, p.basename(src));
          var i = 1;
          while (File(dest).existsSync()) {
            dest = p.join(dir.path, '${p.basenameWithoutExtension(src)} ($i)${p.extension(src)}');
            i++;
          }
          await File(src).copy(dest);
          if (await s.library.indexCompleted(dest) != null) n++;
        }
        if (mounted) _toast('Imported $n files.');
      }
    } catch (e) {
      if (mounted) _toast('Import failed: $e');
    } finally {
      if (mounted) setState(() => _scanning = false);
    }
  }

  void _toast(String m) => ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(m)));

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return Scaffold(
      appBar: AppBar(
        title: const Text('Library'),
        actions: [
          IconButton(
            tooltip: _favOnly ? 'Show all' : 'Show favorites only',
            icon: Icon(_favOnly ? Icons.star : Icons.star_border),
            onPressed: () => setState(() => _favOnly = !_favOnly),
          ),
          PopupMenuButton<(LibrarySort, bool)>(
            tooltip: 'Sort',
            icon: const Icon(Icons.sort),
            onSelected: (v) => setState(() {
              _sort = v.$1;
              _desc = v.$2;
            }),
            itemBuilder: (_) => [
              for (final e in [
                ('Newest first', LibrarySort.dateAdded, true),
                ('Oldest first', LibrarySort.dateAdded, false),
                ('Name A–Z', LibrarySort.name, false),
                ('Name Z–A', LibrarySort.name, true),
                ('Largest first', LibrarySort.size, true),
                ('Longest first', LibrarySort.duration, true),
                ('Recently played', LibrarySort.recentlyPlayed, true),
              ])
                CheckedPopupMenuItem(
                  value: (e.$2, e.$3),
                  checked: _sort == e.$2 && _desc == e.$3,
                  child: Text(e.$1),
                ),
            ],
          ),
          IconButton(
            tooltip: Platform.isWindows ? 'Add folder' : 'Import files',
            icon: const Icon(Icons.create_new_folder_outlined),
            onPressed: _scanning ? null : () => _import(s),
          ),
          IconButton(
            tooltip: 'Rescan download folder',
            icon: _scanning
                ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2))
                : const Icon(Icons.refresh),
            onPressed: _scanning ? null : () => _rescan(s),
          ),
        ],
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(96),
          child: Column(
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                child: TextField(
                  controller: _search,
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: 'Search title, artist, album or file name',
                    prefixIcon: const Icon(Icons.search),
                    suffixIcon: _query.isEmpty
                        ? null
                        : IconButton(
                            tooltip: 'Clear search',
                            icon: const Icon(Icons.close),
                            onPressed: () {
                              _search.clear();
                              setState(() => _query = '');
                            },
                          ),
                    border: const OutlineInputBorder(borderRadius: BorderRadius.all(Radius.circular(24))),
                  ),
                  onChanged: (v) => setState(() => _query = v),
                ),
              ),
              TabBar(
                controller: _tab,
                isScrollable: true,
                tabAlignment: TabAlignment.start,
                tabs: [
                  for (final t in _tabs) Tab(text: t.$1, icon: Icon(t.$3, size: 18), iconMargin: EdgeInsets.zero),
                  const Tab(text: 'Playlists', icon: Icon(Icons.queue_music, size: 18), iconMargin: EdgeInsets.zero),
                ],
              ),
            ],
          ),
        ),
      ),
      body: TabBarView(
        controller: _tab,
        children: [
          for (final t in _tabs)
            MediaListView(
              key: ValueKey(t.$2),
              mediaType: t.$2,
              query: _query,
              favoritesOnly: _favOnly,
              sort: _sort,
              descending: _desc,
            ),
          const PlaylistsTab(),
        ],
      ),
    );
  }
}

class MediaListView extends StatefulWidget {
  const MediaListView({
    super.key,
    required this.mediaType,
    required this.query,
    required this.favoritesOnly,
    required this.sort,
    required this.descending,
  });

  final String mediaType;
  final String query;
  final bool favoritesOnly;
  final LibrarySort sort;
  final bool descending;

  @override
  State<MediaListView> createState() => _MediaListViewState();
}

class _MediaListViewState extends State<MediaListView> {
  Future<List<MediaItem>>? _future;
  int _loadedVersion = -1;
  String _sig = '';

  Future<List<MediaItem>> _load(AppServices s) => s.library.backend.query(
        mediaType: widget.mediaType,
        search: widget.query,
        favoritesOnly: widget.favoritesOnly,
        sort: widget.sort,
        descending: widget.descending,
      );

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.library,
      builder: (context, _) {
        final sig = '${widget.query}|${widget.favoritesOnly}|${widget.sort}|${widget.descending}';
        if (_future == null || _loadedVersion != s.library.version || _sig != sig) {
          _loadedVersion = s.library.version;
          _sig = sig;
          _future = _load(s);
        }
        return FutureBuilder<List<MediaItem>>(
          future: _future,
          builder: (context, snap) {
            if (snap.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snap.hasError) {
              return Center(child: Text('Could not load the library: ${snap.error}'));
            }
            final items = snap.data ?? const [];
            if (items.isEmpty) return _Empty(type: widget.mediaType, filtered: widget.query.isNotEmpty || widget.favoritesOnly);
            if (widget.mediaType == 'image') {
              return GridView.builder(
                padding: const EdgeInsets.all(8),
                gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(maxCrossAxisExtent: 160, mainAxisSpacing: 6, crossAxisSpacing: 6),
                itemCount: items.length,
                itemBuilder: (_, i) => ImageTile(item: items[i], all: items, index: i),
              );
            }
            return ListView.builder(
              padding: const EdgeInsets.only(bottom: 96),
              itemCount: items.length,
              itemBuilder: (_, i) => MediaTile(item: items[i], all: items, index: i),
            );
          },
        );
      },
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.type, required this.filtered});
  final String type;
  final bool filtered;

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final label = switch (type) { 'audio' => 'music', 'video' => 'videos', 'image' => 'images', _ => 'files' };
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(Icons.library_music_outlined, size: 48, color: Theme.of(context).colorScheme.outline),
            const SizedBox(height: 12),
            Text(filtered ? 'Nothing matches your search or filter.' : 'No $label in your library yet.'),
            if (!filtered) ...[
              const SizedBox(height: 4),
              const Text('Completed downloads appear here automatically. Use Rescan or Add to include other files.', textAlign: TextAlign.center),
              const SizedBox(height: 12),
              FilledButton.tonalIcon(
                onPressed: () => s.library.scan(s.settings.downloadDir),
                icon: const Icon(Icons.refresh),
                label: const Text('Rescan download folder'),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
