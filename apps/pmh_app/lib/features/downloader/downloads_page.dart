import 'package:flutter/material.dart';

import '../../app/services.dart';
import 'add_download_dialog.dart';
import 'download_tile.dart';
import 'downloads_controller.dart';

class DownloadsPage extends StatelessWidget {
  const DownloadsPage({super.key});

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.downloads,
      builder: (context, _) {
        final c = s.downloads;
        return DefaultTabController(
          length: DownloadTab.values.length,
          child: Scaffold(
            appBar: AppBar(
              title: const Text('Downloads'),
              actions: [
                if (c.totalSpeed > 0)
                  Center(
                    child: Padding(
                      padding: const EdgeInsets.only(right: 8),
                      child: Text(formatTotal(c.totalSpeed)),
                    ),
                  ),
                IconButton(
                  tooltip: 'Pause all',
                  icon: const Icon(Icons.pause_circle_outline),
                  onPressed: c.pauseAll,
                ),
                IconButton(
                  tooltip: 'Resume all',
                  icon: const Icon(Icons.play_circle_outline),
                  onPressed: c.resumeAll,
                ),
                const SizedBox(width: 8),
              ],
              bottom: TabBar(
                isScrollable: true,
                tabAlignment: TabAlignment.start,
                tabs: [
                  for (final t in DownloadTab.values)
                    Tab(text: '${_tabName(t)} (${c.countFor(t)})'),
                ],
              ),
            ),
            floatingActionButton: FloatingActionButton.extended(
              onPressed: () => showAddDownloadDialog(context),
              icon: const Icon(Icons.add_link),
              label: const Text('Add download'),
            ),
            body: Column(
              children: [
                if (c.lastError != null) _ErrorBanner(message: c.lastError!),
                Expanded(
                  child: TabBarView(
                    children: [
                      for (final t in DownloadTab.values) _TabBody(tab: t),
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

  static String formatTotal(double bps) {
    final mb = bps / (1024 * 1024);
    return mb >= 1
        ? '${mb.toStringAsFixed(1)} MB/s'
        : '${(bps / 1024).toStringAsFixed(0)} KB/s';
  }

  static String _tabName(DownloadTab t) {
    switch (t) {
      case DownloadTab.active:
        return 'Active';
      case DownloadTab.queue:
        return 'Queue';
      case DownloadTab.completed:
        return 'Completed';
      case DownloadTab.failed:
        return 'Failed';
      case DownloadTab.history:
        return 'History';
    }
  }
}

class _ErrorBanner extends StatelessWidget {
  const _ErrorBanner({required this.message});
  final String message;

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    return Container(
      width: double.infinity,
      color: cs.errorContainer,
      padding: const EdgeInsets.all(12),
      child: Text(message, style: TextStyle(color: cs.onErrorContainer)),
    );
  }
}

class _TabBody extends StatelessWidget {
  const _TabBody({required this.tab});
  final DownloadTab tab;

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final items = s.downloads.itemsFor(tab);
    if (items.isEmpty) return _EmptyState(tab: tab);

    final sorted = [...items]..sort((a, b) {
        if (tab == DownloadTab.completed ||
            tab == DownloadTab.history ||
            tab == DownloadTab.failed) {
          return (b.completedAtMs ?? b.createdAtMs)
              .compareTo(a.completedAtMs ?? a.createdAtMs);
        }
        return b.createdAtMs.compareTo(a.createdAtMs);
      });

    final actions = DownloadActions(
      controller: s.downloads,
      onOpen: (d) async {
        final p = d.finalPath;
        if (p == null || !await s.actions.openFile(p)) {
          if (context.mounted) _snack(context, 'The file could not be opened.');
        }
      },
      onReveal: (d) async {
        final p = d.finalPath;
        if (p == null || !await s.actions.revealInFolder(p)) {
          if (context.mounted) _snack(context, s.actions.revealUnavailableMessage);
        }
      },
      onExport: s.actions.supportsExport
          ? (d) async {
              final p = d.finalPath;
              final ok = p != null && await s.actions.exportToShared(p, name: d.fileName);
              if (context.mounted) {
                _snack(context, ok ? 'Saved to your device.' : 'The file could not be saved.');
              }
            }
          : null,
      onConfirmDelete: (d) async =>
          await showDialog<bool>(
            context: context,
            builder: (ctx) => AlertDialog(
              title: const Text('Delete file?'),
              content: Text('"${d.fileName}" will be permanently deleted from your device.'),
              actions: [
                TextButton(
                    onPressed: () => Navigator.pop(ctx, false),
                    child: const Text('Keep')),
                FilledButton(
                    onPressed: () => Navigator.pop(ctx, true),
                    child: const Text('Delete')),
              ],
            ),
          ) ??
          false,
    );

    return Column(
      children: [
        if (tab == DownloadTab.history)
          Align(
            alignment: Alignment.centerRight,
            child: TextButton.icon(
              onPressed: s.downloads.clearHistory,
              icon: const Icon(Icons.clear_all),
              label: const Text('Clear history'),
            ),
          ),
        Expanded(
          child: ListView.builder(
            padding: const EdgeInsets.only(top: 8, bottom: 88),
            itemCount: sorted.length,
            itemBuilder: (_, i) => DownloadTile(
              key: ValueKey(sorted[i].id),
              item: sorted[i],
              actions: actions,
            ),
          ),
        ),
      ],
    );
  }

  void _snack(BuildContext c, String m) =>
      ScaffoldMessenger.of(c).showSnackBar(SnackBar(content: Text(m)));
}

class _EmptyState extends StatelessWidget {
  const _EmptyState({required this.tab});
  final DownloadTab tab;

  @override
  Widget build(BuildContext context) {
    final (icon, text) = switch (tab) {
      DownloadTab.active => (Icons.downloading, 'Nothing is downloading right now.'),
      DownloadTab.queue => (Icons.queue, 'No downloads are waiting.'),
      DownloadTab.completed => (Icons.check_circle_outline, 'Finished downloads will appear here.'),
      DownloadTab.failed => (Icons.error_outline, 'No failed or cancelled downloads.'),
      DownloadTab.history => (Icons.history, 'Your download history is empty.'),
    };
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 48, color: Theme.of(context).colorScheme.outline),
          const SizedBox(height: 12),
          Text(text),
          if (tab == DownloadTab.active || tab == DownloadTab.queue) ...[
            const SizedBox(height: 12),
            FilledButton.tonalIcon(
              onPressed: () => showAddDownloadDialog(context),
              icon: const Icon(Icons.add_link),
              label: const Text('Add a download'),
            ),
          ],
        ],
      ),
    );
  }
}
