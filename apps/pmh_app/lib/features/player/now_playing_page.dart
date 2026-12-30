import 'package:flutter/material.dart';

import '../../app/services.dart';
import '../../core/format.dart';
import '../library/library_service.dart';
import '../library/media_widgets.dart';
import 'player_controller.dart';

void openNowPlaying(BuildContext context) {
  Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => const NowPlayingPage()));
}

class NowPlayingPage extends StatelessWidget {
  const NowPlayingPage({super.key});

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.player,
      builder: (context, _) {
        final p = s.player;
        final m = p.current;
        if (m == null) {
          return Scaffold(
            appBar: AppBar(title: const Text('Now playing')),
            body: const Center(child: Text('Nothing is playing.')),
          );
        }
        final isVideo = m.mediaType == 'video';
        final video = isVideo ? p.engine.buildVideoSurface(context) : null;
        final wide = MediaQuery.sizeOf(context).width >= 900;

        final main = Column(
          children: [
            Expanded(
              child: isVideo && video != null
                  ? Container(color: Colors.black, child: video)
                  : Center(
                      child: Padding(
                        padding: const EdgeInsets.all(24),
                        child: LayoutBuilder(
                          builder: (_, c) {
                            final side = (c.biggest.shortestSide).clamp(120.0, 360.0);
                            return CoverArt(item: m, size: side, radius: 16);
                          },
                        ),
                      ),
                    ),
            ),
            _Controls(player: p),
          ],
        );

        return Scaffold(
          appBar: AppBar(
            title: Text(displayTitle(m), overflow: TextOverflow.ellipsis),
            actions: [
              IconButton(
                tooltip: m.favorite ? 'Remove from favorites' : 'Add to favorites',
                icon: Icon(m.favorite ? Icons.star : Icons.star_border),
                onPressed: () async {
                  await s.library.setFavorite(m, !m.favorite);
                },
              ),
              IconButton(tooltip: 'Add to playlist', icon: const Icon(Icons.playlist_add), onPressed: () => showAddToPlaylist(context, m)),
              if (!wide)
                IconButton(
                  tooltip: 'Queue',
                  icon: const Icon(Icons.queue_music),
                  onPressed: () => showModalBottomSheet<void>(
                    context: context,
                    isScrollControlled: true,
                    showDragHandle: true,
                    builder: (_) => SizedBox(
                      height: MediaQuery.sizeOf(context).height * 0.7,
                      child: ServicesScope(services: s, child: const QueueList()),
                    ),
                  ),
                ),
            ],
          ),
          body: wide
              ? Row(children: [Expanded(flex: 3, child: main), const VerticalDivider(width: 1), const Expanded(flex: 2, child: QueueList())])
              : main,
        );
      },
    );
  }
}

class _Controls extends StatelessWidget {
  const _Controls({required this.player});
  final PlayerController player;

  @override
  Widget build(BuildContext context) {
    final p = player;
    final m = p.current!;
    final total = p.duration.inMilliseconds.toDouble();
    final pos = p.position.inMilliseconds.toDouble().clamp(0.0, total > 0 ? total : 1.0);
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (m.mediaType == 'audio') ...[
            Text(displayTitle(m), style: theme.textTheme.titleLarge, maxLines: 1, overflow: TextOverflow.ellipsis),
            if (m.artist != null) Text(m.artist!, style: theme.textTheme.bodyMedium),
            const SizedBox(height: 8),
          ],
          if (p.error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text('Playback problem: ${p.error}', style: TextStyle(color: theme.colorScheme.error)),
            ),
          Row(
            children: [
              SizedBox(width: 52, child: Text(formatDuration(p.position), style: theme.textTheme.bodySmall)),
              Expanded(
                child: Slider(
                  value: pos,
                  max: total > 0 ? total : 1.0,
                  onChanged: total > 0 ? (v) => p.seek(Duration(milliseconds: v.round())) : null,
                  semanticFormatterCallback: (v) => formatDuration(Duration(milliseconds: v.round())),
                ),
              ),
              SizedBox(width: 52, child: Text(formatDuration(p.duration), textAlign: TextAlign.end, style: theme.textTheme.bodySmall)),
            ],
          ),
          Wrap(
            alignment: WrapAlignment.center,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 4,
            children: [
              IconButton(
                tooltip: p.shuffle ? 'Shuffle on' : 'Shuffle off',
                icon: Icon(Icons.shuffle, color: p.shuffle ? theme.colorScheme.primary : null),
                onPressed: () => p.setShuffle(!p.shuffle),
              ),
              IconButton(tooltip: 'Previous', iconSize: 32, icon: const Icon(Icons.skip_previous), onPressed: p.hasPrevious ? p.previous : null),
              IconButton.filled(
                tooltip: p.isPlaying ? 'Pause' : 'Play',
                iconSize: 36,
                icon: Icon(p.isPlaying ? Icons.pause : Icons.play_arrow),
                onPressed: p.togglePlay,
              ),
              IconButton(tooltip: 'Next', iconSize: 32, icon: const Icon(Icons.skip_next), onPressed: p.hasNext ? p.next : null),
              IconButton(
                tooltip: switch (p.repeat) { QueueRepeat.off => 'Repeat off', QueueRepeat.all => 'Repeat all', QueueRepeat.one => 'Repeat one' },
                icon: Icon(
                  p.repeat == QueueRepeat.one ? Icons.repeat_one : Icons.repeat,
                  color: p.repeat == QueueRepeat.off ? null : theme.colorScheme.primary,
                ),
                onPressed: p.cycleRepeat,
              ),
            ],
          ),
          Row(
            children: [
              const Icon(Icons.volume_down, size: 20),
              SizedBox(
                width: 160,
                child: Slider(value: p.volume, onChanged: p.setVolume, semanticFormatterCallback: (v) => '${(v * 100).round()}%'),
              ),
              const Icon(Icons.volume_up, size: 20),
              const Spacer(),
              PopupMenuButton<double>(
                tooltip: 'Playback speed',
                initialValue: p.rate,
                onSelected: p.setRate,
                itemBuilder: (_) => [
                  for (final r in const [0.5, 0.75, 1.0, 1.25, 1.5, 2.0])
                    CheckedPopupMenuItem(value: r, checked: p.rate == r, child: Text('${r}x')),
                ],
                child: Padding(
                  padding: const EdgeInsets.all(8),
                  child: Row(children: [const Icon(Icons.speed), const SizedBox(width: 4), Text('${p.rate}x')]),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class QueueList extends StatelessWidget {
  const QueueList({super.key});

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.player,
      builder: (context, _) {
        final p = s.player;
        final q = p.queue;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
              child: Text('Queue (${q.length})', style: Theme.of(context).textTheme.titleMedium),
            ),
            Expanded(
              child: ListView.builder(
                itemCount: q.length,
                itemBuilder: (_, i) {
                  final m = q[i];
                  final current = i == p.currentQueueIndex;
                  return ListTile(
                    selected: current,
                    leading: current ? const Icon(Icons.equalizer) : CoverArt(item: m, size: 36),
                    title: Text(displayTitle(m), maxLines: 1, overflow: TextOverflow.ellipsis),
                    subtitle: m.artist == null ? null : Text(m.artist!, maxLines: 1, overflow: TextOverflow.ellipsis),
                    onTap: () => p.jumpTo(i),
                    trailing: IconButton(tooltip: 'Remove from queue', icon: const Icon(Icons.close), onPressed: () => p.removeFromQueue(i)),
                  );
                },
              ),
            ),
          ],
        );
      },
    );
  }
}

// Re-export for convenience of callers that only import this page.
typedef QueueItem = MediaItem;
