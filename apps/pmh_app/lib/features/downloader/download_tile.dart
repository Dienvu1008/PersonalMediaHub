import 'package:flutter/material.dart';

import '../../core/format.dart';
import 'download_backend.dart';
import 'downloads_controller.dart';

String stateLabel(DownloadState s) {
  switch (s) {
    case DownloadState.pending:
      return 'Pending';
    case DownloadState.resolving:
      return 'Resolving';
    case DownloadState.awaitingSelection:
      return 'Choose format';
    case DownloadState.queued:
      return 'Queued';
    case DownloadState.downloading:
      return 'Downloading';
    case DownloadState.paused:
      return 'Paused';
    case DownloadState.interrupted:
      return 'Interrupted';
    case DownloadState.retrying:
      return 'Retrying';
    case DownloadState.verifying:
      return 'Verifying';
    case DownloadState.completed:
      return 'Completed';
    case DownloadState.failed:
      return 'Failed';
    case DownloadState.cancelled:
      return 'Cancelled';
  }
}

String errorTitle(String? kind) {
  switch (kind) {
    case 'network':
      return 'Network error';
    case 'server':
      return 'Server error';
    case 'access_denied':
      return 'Access denied';
    case 'not_found':
      return 'File not found';
    case 'rate_limited':
      return 'Rate limited';
    case 'unsupported_source':
      return 'Unsupported source';
    case 'resume_unavailable':
      return 'Resume unavailable';
    case 'insufficient_storage':
      return 'Not enough storage';
    case 'invalid_media':
      return 'Invalid file';
    case 'platform_restriction':
      return 'Blocked by the system';
    case 'storage':
      return 'Storage error';
    default:
      return 'Error';
  }
}

IconData iconForFile(String name, String? mime) {
  final n = name.toLowerCase();
  final m = mime ?? '';
  if (m.startsWith('audio/') || RegExp(r'\.(mp3|m4a|flac|wav|ogg|opus|aac)$').hasMatch(n)) {
    return Icons.audiotrack;
  }
  if (m.startsWith('video/') || RegExp(r'\.(mp4|mkv|webm|avi|mov)$').hasMatch(n)) {
    return Icons.movie;
  }
  if (m.startsWith('image/') || RegExp(r'\.(jpg|jpeg|png|gif|webp)$').hasMatch(n)) {
    return Icons.image;
  }
  if (RegExp(r'\.(zip|7z|rar|tar|gz)$').hasMatch(n)) return Icons.folder_zip;
  return Icons.insert_drive_file;
}

class DownloadActions {
  const DownloadActions({
    required this.controller,
    required this.onOpen,
    required this.onReveal,
    required this.onConfirmDelete,
    this.onExport,
  });
  final DownloadsController controller;
  final void Function(DownloadView) onOpen;
  final void Function(DownloadView) onReveal;
  final Future<bool> Function(DownloadView) onConfirmDelete;

  /// Non-null only where the platform can copy files to shared storage.
  final void Function(DownloadView)? onExport;
}

class DownloadTile extends StatelessWidget {
  const DownloadTile({super.key, required this.item, required this.actions});

  final DownloadView item;
  final DownloadActions actions;

  double? get _progress {
    final t = item.totalBytes;
    if (t == null || t == BigInt.zero) return null;
    return (item.downloadedBytes.toDouble() / t.toDouble()).clamp(0.0, 1.0);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final c = actions.controller;
    final s = item.state;
    final active = isActiveState(s);
    final progress = _progress;

    final sub = <String>[];
    if (item.totalBytes != null) {
      sub.add(s == DownloadState.completed
          ? formatBytes(item.totalBytes!.toInt())
          : '${formatBytes(item.downloadedBytes.toInt())} / ${formatBytes(item.totalBytes!.toInt())}');
    } else if (item.downloadedBytes > BigInt.zero) {
      sub.add(formatBytes(item.downloadedBytes.toInt()));
    }
    if (s == DownloadState.downloading) {
      sub.add(formatSpeed(item.speedBps));
      sub.add('ETA ${formatEta(item.etaSecs?.toInt())}');
    }
    sub.add(stateLabel(s));

    final buttons = <Widget>[];
    Widget btn(IconData i, String tip, VoidCallback f) =>
        IconButton(icon: Icon(i), tooltip: tip, onPressed: f);
    switch (s) {
      case DownloadState.downloading:
      case DownloadState.retrying:
      case DownloadState.queued:
        buttons.add(btn(Icons.pause, 'Pause', () => c.pause(item.id)));
        buttons.add(btn(Icons.close, 'Cancel', () => c.cancel(item.id)));
      case DownloadState.paused:
      case DownloadState.interrupted:
        buttons.add(btn(Icons.play_arrow, 'Resume', () => c.resume(item.id)));
        buttons.add(btn(Icons.close, 'Cancel', () => c.cancel(item.id)));
      case DownloadState.failed:
      case DownloadState.cancelled:
        buttons.add(btn(Icons.refresh, 'Retry', () => c.retry(item.id)));
        buttons.add(btn(Icons.delete_outline, 'Remove from list',
            () => c.remove(item.id)));
      case DownloadState.completed:
        buttons.add(btn(Icons.play_circle_outline, 'Open file',
            () => actions.onOpen(item)));
        if (actions.onExport != null) {
          buttons.add(btn(Icons.save_alt, 'Save to device (Music, Movies, Pictures or Downloads)',
              () => actions.onExport!(item)));
        }
        buttons.add(btn(Icons.folder_open, 'Show in folder',
            () => actions.onReveal(item)));
        buttons.add(PopupMenuButton<String>(
          tooltip: 'More',
          onSelected: (v) async {
            if (v == 'remove') {
              c.remove(item.id);
            } else if (v == 'delete' && await actions.onConfirmDelete(item)) {
              c.remove(item.id, deleteFile: true);
            }
          },
          itemBuilder: (_) => const [
            PopupMenuItem(value: 'remove', child: Text('Remove from list')),
            PopupMenuItem(value: 'delete', child: Text('Delete file…')),
          ],
        ));
      case DownloadState.pending:
      case DownloadState.resolving:
      case DownloadState.awaitingSelection:
      case DownloadState.verifying:
        break;
    }

    final failed = s == DownloadState.failed;
    final retryingErr = s == DownloadState.retrying || s == DownloadState.interrupted;

    return Card(
      margin: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 12, 8, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(iconForFile(item.fileName, item.mimeType),
                    color: theme.colorScheme.primary),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(item.fileName,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.titleMedium),
                      const SizedBox(height: 2),
                      Text(sub.join('  •  '),
                          style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant)),
                    ],
                  ),
                ),
                ...buttons,
              ],
            ),
            if (active || s == DownloadState.paused || s == DownloadState.queued && item.downloadedBytes > BigInt.zero)
              Padding(
                padding: const EdgeInsets.only(top: 8, right: 8),
                child: LinearProgressIndicator(
                  value: progress,
                  semanticsLabel: 'Download progress',
                  minHeight: 6,
                  borderRadius: BorderRadius.circular(3),
                ),
              ),
            if ((failed || retryingErr) && item.errorMessage != null)
              Padding(
                padding: const EdgeInsets.only(top: 8, right: 8),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Icon(Icons.error_outline,
                        size: 16, color: theme.colorScheme.error),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Text(
                        '${errorTitle(item.errorKind)}: ${item.errorMessage}',
                        style: theme.textTheme.bodySmall
                            ?.copyWith(color: theme.colorScheme.error),
                      ),
                    ),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }
}
