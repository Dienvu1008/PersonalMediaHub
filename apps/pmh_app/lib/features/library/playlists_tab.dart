import 'package:flutter/material.dart';

import '../../app/services.dart';
import '../player/now_playing_page.dart';
import 'library_service.dart';
import 'media_widgets.dart';

class PlaylistsTab extends StatefulWidget {
  const PlaylistsTab({super.key});

  @override
  State<PlaylistsTab> createState() => _PlaylistsTabState();
}

class _PlaylistsTabState extends State<PlaylistsTab> {
  int _version = -1;
  Future<List<PlaylistView>>? _future;

  Future<void> _create(AppServices s) async {
    final name = await promptText(context, title: 'New playlist', label: 'Name');
    if (name == null) return;
    try {
      await s.library.backend.createPlaylist(name);
      s.library.markChanged();
    } catch (e) {
      if (mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(_clean(e))));
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.library,
      builder: (context, _) {
        if (_future == null || _version != s.library.version) {
          _version = s.library.version;
          _future = s.library.backend.playlists();
        }
        return Scaffold(
          floatingActionButton: FloatingActionButton.extended(
            onPressed: () => _create(s),
            icon: const Icon(Icons.add),
            label: const Text('New playlist'),
          ),
          body: FutureBuilder<List<PlaylistView>>(
            future: _future,
            builder: (context, snap) {
              if (snap.connectionState != ConnectionState.done) return const Center(child: CircularProgressIndicator());
              final lists = snap.data ?? const [];
              if (lists.isEmpty) {
                return const Center(child: Text('No playlists yet. Create one, then add songs from the library.'));
              }
              return ListView.builder(
                padding: const EdgeInsets.only(bottom: 96),
                itemCount: lists.length,
                itemBuilder: (_, i) {
                  final l = lists[i];
                  return ListTile(
                    leading: const Icon(Icons.queue_music),
                    title: Text(l.name),
                    subtitle: Text('${l.itemCount} item${l.itemCount == 1 ? '' : 's'}'),
                    onTap: () => Navigator.of(context).push(
                      MaterialPageRoute<void>(builder: (_) => ServicesScope(services: s, child: PlaylistPage(playlist: l))),
                    ),
                    trailing: PopupMenuButton<String>(
                      tooltip: 'More',
                      onSelected: (v) async {
                        if (v == 'rename') {
                          final n = await promptText(context, title: 'Rename playlist', label: 'Name', initial: l.name);
                          if (n == null) return;
                          try {
                            await s.library.backend.renamePlaylist(l.id, n);
                            s.library.markChanged();
                          } catch (e) {
                            if (context.mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(_clean(e))));
                          }
                        } else if (v == 'delete') {
                          final ok = await showDialog<bool>(
                            context: context,
                            builder: (ctx) => AlertDialog(
                              title: Text('Delete "${l.name}"?'),
                              content: const Text('The songs stay in your library.'),
                              actions: [
                                TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
                                FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Delete')),
                              ],
                            ),
                          );
                          if (ok == true) {
                            await s.library.backend.deletePlaylist(l.id);
                            s.library.markChanged();
                          }
                        }
                      },
                      itemBuilder: (_) => const [
                        PopupMenuItem(value: 'rename', child: Text('Rename')),
                        PopupMenuItem(value: 'delete', child: Text('Delete')),
                      ],
                    ),
                  );
                },
              );
            },
          ),
        );
      },
    );
  }
}

String _clean(Object e) => e.toString().replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '').replaceFirst(RegExp(r'^AnyhowException\((.*)\)$', dotAll: true), r'$1');

class PlaylistPage extends StatefulWidget {
  const PlaylistPage({super.key, required this.playlist});
  final PlaylistView playlist;

  @override
  State<PlaylistPage> createState() => _PlaylistPageState();
}

class _PlaylistPageState extends State<PlaylistPage> {
  List<PlaylistEntry>? _entries;
  bool _inited = false;

  Future<void> _reload(AppServices s) async {
    final e = await s.library.backend.playlistEntries(widget.playlist.id);
    if (mounted) setState(() => _entries = e);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_inited) {
      _inited = true;
      _reload(ServicesScope.of(context));
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final entries = _entries;
    final playable = entries?.where((e) => !e.media.missing).toList() ?? const <PlaylistEntry>[];
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.playlist.name),
        actions: [
          IconButton(
            tooltip: 'Play all',
            icon: const Icon(Icons.play_arrow),
            onPressed: playable.isEmpty
                ? null
                : () async {
                    await s.player.playQueue([for (final e in playable) e.media]);
                    if (context.mounted) openNowPlaying(context);
                  },
          ),
          IconButton(
            tooltip: 'Shuffle play',
            icon: const Icon(Icons.shuffle),
            onPressed: playable.isEmpty
                ? null
                : () async {
                    await s.player.setShuffle(true);
                    await s.player.playQueue([for (final e in playable) e.media]);
                    if (context.mounted) openNowPlaying(context);
                  },
          ),
        ],
      ),
      body: entries == null
          ? const Center(child: CircularProgressIndicator())
          : entries.isEmpty
              ? const Center(child: Text('This playlist is empty. Use "Add to playlist" on a song.'))
              : ReorderableListView.builder(
                  itemCount: entries.length,
                  onReorderItem: (from, to) async {
                    final moved = entries[from];
                    setState(() {
                      final l = [...entries];
                      l.removeAt(from);
                      l.insert(to, moved);
                      _entries = l;
                    });
                    await s.library.backend.movePlaylistItem(widget.playlist.id, moved.itemId, to);
                  },
                  itemBuilder: (_, i) {
                    final e = entries[i];
                    final m = e.media;
                    return ListTile(
                      key: ValueKey(e.itemId),
                      leading: CoverArt(item: m, size: 40),
                      title: Text(displayTitle(m), maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: Text(m.missing ? 'File is missing' : (m.artist ?? m.fileName), maxLines: 1, overflow: TextOverflow.ellipsis),
                      enabled: !m.missing,
                      onTap: () async {
                        final q = [for (final x in playable) x.media];
                        await s.player.playQueue(q, startIndex: q.indexWhere((x) => x.id == m.id));
                        if (context.mounted && m.mediaType == 'video') openNowPlaying(context);
                      },
                      trailing: IconButton(
                        tooltip: 'Remove from playlist',
                        icon: const Icon(Icons.remove_circle_outline),
                        onPressed: () async {
                          await s.library.backend.removePlaylistItem(e.itemId);
                          s.library.markChanged();
                          await _reload(s);
                        },
                      ),
                    );
                  },
                ),
    );
  }
}
