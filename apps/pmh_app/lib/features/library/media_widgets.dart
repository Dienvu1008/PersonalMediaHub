import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../app/services.dart';
import '../../core/format.dart';
import '../player/now_playing_page.dart';
import 'library_service.dart';

String _describe(MediaItem m) {
  final parts = <String>[
    if (m.artist != null) m.artist!,
    if (m.album != null) m.album!,
    if (m.durationMs != null) formatDuration(Duration(milliseconds: m.durationMs!.toInt())),
    formatBytes(m.sizeBytes.toInt()),
  ];
  return parts.join('  •  ');
}

String displayTitle(MediaItem m) => (m.title != null && m.title!.isNotEmpty) ? m.title! : m.fileName;

/// Embedded album art for audio, with a generic icon fallback.
class CoverArt extends StatefulWidget {
  const CoverArt({super.key, required this.item, this.size = 48, this.radius = 6});
  final MediaItem item;
  final double size;
  final double radius;

  @override
  State<CoverArt> createState() => _CoverArtState();
}

class _CoverArtState extends State<CoverArt> {
  static final _cache = <int, Uint8List?>{};
  Future<Uint8List?>? _future;

  Future<Uint8List?> _load(AppServices s) async {
    if (_cache.containsKey(widget.item.id)) return _cache[widget.item.id];
    final data = widget.item.mediaType == 'audio' ? await s.library.backend.coverArt(widget.item.id) : null;
    if (_cache.length > 200) _cache.clear();
    return _cache[widget.item.id] = data;
  }

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    _future ??= _load(s);
    final cs = Theme.of(context).colorScheme;
    final icon = switch (widget.item.mediaType) {
      'audio' => Icons.audiotrack,
      'video' => Icons.movie,
      'image' => Icons.image,
      _ => Icons.insert_drive_file,
    };
    return ClipRRect(
      borderRadius: BorderRadius.circular(widget.radius),
      child: SizedBox(
        width: widget.size,
        height: widget.size,
        child: FutureBuilder<Uint8List?>(
          future: _future,
          builder: (_, snap) {
            final d = snap.data;
            if (d != null) {
              return Image.memory(d, fit: BoxFit.cover, gaplessPlayback: true, errorBuilder: (_, _, _) => _fallback(cs, icon));
            }
            return _fallback(cs, icon);
          },
        ),
      ),
    );
  }

  Widget _fallback(ColorScheme cs, IconData icon) => ColoredBox(
        color: cs.secondaryContainer,
        child: Icon(icon, color: cs.onSecondaryContainer, size: widget.size * 0.5),
      );
}

class MediaTile extends StatelessWidget {
  const MediaTile({super.key, required this.item, required this.all, required this.index});
  final MediaItem item;
  final List<MediaItem> all;
  final int index;

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final playable = item.mediaType == 'audio' || item.mediaType == 'video';
    return ListTile(
      leading: CoverArt(item: item),
      title: Text(displayTitle(item), maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text(_describe(item), maxLines: 1, overflow: TextOverflow.ellipsis),
      onTap: () async {
        if (playable) {
          final queue = all.where((m) => m.mediaType == item.mediaType).toList();
          await s.player.playQueue(queue, startIndex: queue.indexWhere((m) => m.id == item.id));
          if (item.mediaType == 'video' && context.mounted) openNowPlaying(context);
        } else {
          final ok = await s.actions.openFile(item.path);
          if (!ok && context.mounted) {
            ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('The file could not be opened.')));
          }
        }
      },
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          IconButton(
            tooltip: item.favorite ? 'Remove from favorites' : 'Add to favorites',
            icon: Icon(item.favorite ? Icons.star : Icons.star_border),
            onPressed: () => s.library.setFavorite(item, !item.favorite),
          ),
          MediaMenu(item: item),
        ],
      ),
    );
  }
}

class MediaMenu extends StatelessWidget {
  const MediaMenu({super.key, required this.item});
  final MediaItem item;

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final playable = item.mediaType == 'audio' || item.mediaType == 'video';
    return PopupMenuButton<String>(
      tooltip: 'More',
      onSelected: (v) async {
        switch (v) {
          case 'next':
            await s.player.playNext(item);
          case 'queue':
            await s.player.enqueue(item);
          case 'playlist':
            await showAddToPlaylist(context, item);
          case 'info':
            await showMediaInfo(context, item);
          case 'reveal':
            if (!await s.actions.revealInFolder(item.path) && context.mounted) {
              ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(s.actions.revealUnavailableMessage)));
            }
          case 'remove':
            await s.library.delete(item, deleteFile: false);
          case 'delete':
            await confirmDeleteFile(context, item);
        }
      },
      itemBuilder: (_) => [
        if (playable) const PopupMenuItem(value: 'next', child: Text('Play next')),
        if (playable) const PopupMenuItem(value: 'queue', child: Text('Add to queue')),
        const PopupMenuItem(value: 'playlist', child: Text('Add to playlist…')),
        const PopupMenuItem(value: 'info', child: Text('File information')),
        const PopupMenuItem(value: 'reveal', child: Text('Show in folder')),
        const PopupMenuDivider(),
        const PopupMenuItem(value: 'remove', child: Text('Remove from library')),
        const PopupMenuItem(value: 'delete', child: Text('Delete file…')),
      ],
    );
  }
}

Future<void> confirmDeleteFile(BuildContext context, MediaItem item) async {
  final s = ServicesScope.of(context);
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Delete file?'),
      content: Text('"${item.fileName}" will be permanently deleted from your device. This cannot be undone.'),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Keep')),
        FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Delete')),
      ],
    ),
  );
  if (ok == true) {
    if (s.player.current?.id == item.id) await s.player.stop();
    await s.library.delete(item, deleteFile: true);
  }
}

Future<void> showMediaInfo(BuildContext context, MediaItem m) {
  Widget row(String k, String? v) => v == null || v.isEmpty
      ? const SizedBox.shrink()
      : Padding(
          padding: const EdgeInsets.symmetric(vertical: 3),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            SizedBox(width: 90, child: Text(k, style: Theme.of(context).textTheme.bodySmall)),
            Expanded(child: SelectableText(v)),
          ]),
        );
  return showDialog<void>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('File information'),
      content: SingleChildScrollView(
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          row('Name', m.fileName),
          row('Title', m.title),
          row('Artist', m.artist),
          row('Album', m.album),
          row('Type', m.mimeType ?? m.mediaType),
          row('Size', formatBytes(m.sizeBytes.toInt())),
          row('Duration', m.durationMs == null ? null : formatDuration(Duration(milliseconds: m.durationMs!.toInt()))),
          row('Location', m.path),
          row('Source', m.sourceUrl),
          row('Added', DateTime.fromMillisecondsSinceEpoch(m.addedAtMs).toLocal().toString().split('.').first),
        ]),
      ),
      actions: [TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Close'))],
    ),
  );
}

Future<void> showAddToPlaylist(BuildContext context, MediaItem item) async {
  final s = ServicesScope.of(context);
  final lists = await s.library.backend.playlists();
  if (!context.mounted) return;
  final choice = await showDialog<int>(
    context: context,
    builder: (ctx) => SimpleDialog(
      title: const Text('Add to playlist'),
      children: [
        for (final l in lists)
          SimpleDialogOption(onPressed: () => Navigator.pop(ctx, l.id), child: Text('${l.name}  (${l.itemCount})')),
        SimpleDialogOption(onPressed: () => Navigator.pop(ctx, -1), child: const Text('New playlist…')),
      ],
    ),
  );
  if (choice == null || !context.mounted) return;
  var id = choice;
  if (choice == -1) {
    final name = await promptText(context, title: 'New playlist', label: 'Name');
    if (name == null || !context.mounted) return;
    try {
      id = await s.library.backend.createPlaylist(name);
    } catch (e) {
      if (context.mounted) ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(_clean(e))));
      return;
    }
  }
  await s.library.backend.addToPlaylist(id, item.id);
  s.library.markChanged();
  if (context.mounted) ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Added to playlist.')));
}

String _clean(Object e) => e.toString().replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '').replaceFirst(RegExp(r'^AnyhowException\((.*)\)$', dotAll: true), r'$1');

Future<String?> promptText(BuildContext context, {required String title, required String label, String initial = ''}) {
  final c = TextEditingController(text: initial);
  return showDialog<String>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: Text(title),
      content: TextField(
        controller: c,
        autofocus: true,
        decoration: InputDecoration(labelText: label),
        onSubmitted: (v) => Navigator.pop(ctx, v.trim().isEmpty ? null : v.trim()),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Cancel')),
        FilledButton(onPressed: () => Navigator.pop(ctx, c.text.trim().isEmpty ? null : c.text.trim()), child: const Text('OK')),
      ],
    ),
  );
}

class ImageTile extends StatelessWidget {
  const ImageTile({super.key, required this.item, required this.all, required this.index});
  final MediaItem item;
  final List<MediaItem> all;
  final int index;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: () => Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => ImageViewerPage(items: all, initial: index))),
      borderRadius: BorderRadius.circular(8),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(8),
        child: Image.file(
          File(item.path),
          fit: BoxFit.cover,
          cacheWidth: 320,
          errorBuilder: (_, _, _) => const ColoredBox(color: Colors.black12, child: Icon(Icons.broken_image)),
        ),
      ),
    );
  }
}

class ImageViewerPage extends StatefulWidget {
  const ImageViewerPage({super.key, required this.items, required this.initial});
  final List<MediaItem> items;
  final int initial;

  @override
  State<ImageViewerPage> createState() => _ImageViewerPageState();
}

class _ImageViewerPageState extends State<ImageViewerPage> {
  late final PageController _pc = PageController(initialPage: widget.initial);
  late int _i = widget.initial;

  @override
  void dispose() {
    _pc.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final m = widget.items[_i];
    return Scaffold(
      backgroundColor: Colors.black,
      appBar: AppBar(
        title: Text(displayTitle(m), overflow: TextOverflow.ellipsis),
        actions: [IconButton(tooltip: 'File information', icon: const Icon(Icons.info_outline), onPressed: () => showMediaInfo(context, m))],
      ),
      body: PageView.builder(
        controller: _pc,
        itemCount: widget.items.length,
        onPageChanged: (i) => setState(() => _i = i),
        itemBuilder: (_, i) => InteractiveViewer(
          maxScale: 6,
          child: Center(
            child: Image.file(
              File(widget.items[i].path),
              errorBuilder: (_, _, _) => const Icon(Icons.broken_image, color: Colors.white54, size: 64),
            ),
          ),
        ),
      ),
    );
  }
}

/// Small bar shown above the navigation while something is loaded in the player.
class MiniPlayer extends StatelessWidget {
  const MiniPlayer({super.key});

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.player,
      builder: (context, _) {
        final p = s.player;
        final m = p.current;
        if (m == null) return const SizedBox.shrink();
        final total = p.duration.inMilliseconds;
        final frac = total <= 0 ? 0.0 : (p.position.inMilliseconds / total).clamp(0.0, 1.0);
        return Material(
          elevation: 3,
          color: Theme.of(context).colorScheme.surfaceContainerHigh,
          child: InkWell(
            onTap: () => openNowPlaying(context),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                LinearProgressIndicator(value: frac, minHeight: 2),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                  child: Row(
                    children: [
                      CoverArt(item: m, size: 40),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(displayTitle(m), maxLines: 1, overflow: TextOverflow.ellipsis),
                            if (m.artist != null) Text(m.artist!, maxLines: 1, overflow: TextOverflow.ellipsis, style: Theme.of(context).textTheme.bodySmall),
                          ],
                        ),
                      ),
                      IconButton(tooltip: 'Previous', icon: const Icon(Icons.skip_previous), onPressed: p.hasPrevious ? p.previous : null),
                      IconButton(
                        tooltip: p.isPlaying ? 'Pause' : 'Play',
                        icon: Icon(p.isPlaying ? Icons.pause : Icons.play_arrow),
                        onPressed: p.togglePlay,
                      ),
                      IconButton(tooltip: 'Next', icon: const Icon(Icons.skip_next), onPressed: p.hasNext ? p.next : null),
                    ],
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}
