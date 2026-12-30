import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../app/services.dart';
import '../../core/format.dart';
import '../../core/url_intake.dart';
import '../downloader/download_backend.dart';
import '../downloader/download_tile.dart';
import '../downloader/downloads_controller.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key, required this.onOpenDownloads});
  final VoidCallback onOpenDownloads;

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  final _url = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  void _go(AppServices s) {
    final ok = s.intake.submit(_url.text, IntakeSource.manual);
    setState(() => _error = ok ? null : 'Enter a link starting with http:// or https://');
    if (ok) _url.clear();
  }

  Future<void> _paste(AppServices s) async {
    final d = await Clipboard.getData(Clipboard.kTextPlain);
    final ok = s.intake.submit(d?.text, IntakeSource.clipboard);
    setState(() => _error = ok ? null : 'The clipboard does not contain a web link.');
  }

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const Text('Personal Media Hub')),
      body: ListenableBuilder(
        listenable: s.downloads,
        builder: (context, _) {
          final active = s.downloads.itemsFor(DownloadTab.active);
          final recent = s.downloads
              .itemsFor(DownloadTab.completed)
              .take(5)
              .toList();
          return ListView(
            padding: const EdgeInsets.all(16),
            children: [
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Download from a link', style: theme.textTheme.titleLarge),
                      const SizedBox(height: 4),
                      Text(
                        'Paste a direct link to an audio, video, image or other file you are allowed to download.',
                        style: theme.textTheme.bodyMedium,
                      ),
                      const SizedBox(height: 12),
                      TextField(
                        controller: _url,
                        keyboardType: TextInputType.url,
                        decoration: InputDecoration(
                          labelText: 'Link',
                          hintText: 'https://example.com/file.mp3',
                          errorText: _error,
                          suffixIcon: IconButton(
                            tooltip: 'Paste from clipboard',
                            icon: const Icon(Icons.content_paste),
                            onPressed: () => _paste(s),
                          ),
                        ),
                        onSubmitted: (_) => _go(s),
                      ),
                      const SizedBox(height: 12),
                      Align(
                        alignment: Alignment.centerRight,
                        child: FilledButton.icon(
                          onPressed: () => _go(s),
                          icon: const Icon(Icons.download),
                          label: const Text('Continue'),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 16),
              _SectionHeader(
                title: 'In progress',
                trailing: TextButton(
                    onPressed: widget.onOpenDownloads,
                    child: const Text('All downloads')),
              ),
              if (active.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(12),
                  child: Text('Nothing is downloading.'),
                )
              else
                for (final d in active)
                  _CompactRow(item: d),
              const SizedBox(height: 16),
              const _SectionHeader(title: 'Recently completed'),
              if (recent.isEmpty)
                const Padding(
                  padding: EdgeInsets.all(12),
                  child: Text('No completed downloads yet.'),
                )
              else
                for (final d in recent) _CompactRow(item: d, s: s),
            ],
          );
        },
      ),
    );
  }
}

class _SectionHeader extends StatelessWidget {
  const _SectionHeader({required this.title, this.trailing});
  final String title;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) => Row(
        children: [
          Expanded(child: Text(title, style: Theme.of(context).textTheme.titleMedium)),
          ?trailing,
        ],
      );
}

class _CompactRow extends StatelessWidget {
  const _CompactRow({required this.item, this.s});
  final DownloadView item;
  final AppServices? s;

  @override
  Widget build(BuildContext context) {
    final total = item.totalBytes?.toDouble();
    final progress = total == null || total == 0 ? null : item.downloadedBytes.toDouble() / total;
    return ListTile(
      leading: Icon(iconForFile(item.fileName, item.mimeType)),
      title: Text(item.fileName, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: isActiveState(item.state)
          ? Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text('${formatSpeed(item.speedBps)} • ETA ${formatEta(item.etaSecs?.toInt())}'),
                const SizedBox(height: 4),
                LinearProgressIndicator(value: progress),
              ],
            )
          : Text(formatBytes(item.totalBytes?.toInt())),
      trailing: item.state == DownloadState.completed && s != null && item.finalPath != null
          ? IconButton(
              tooltip: 'Open',
              icon: const Icon(Icons.play_circle_outline),
              onPressed: () => s!.actions.openFile(item.finalPath!),
            )
          : null,
    );
  }
}
