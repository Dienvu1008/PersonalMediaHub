import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../../app/services.dart';
import '../../core/format.dart';
import '../library/library_service.dart';

/// Storage maintenance: consistency check, orphan cleanup, backup and restore.
class StorageSection extends StatefulWidget {
  const StorageSection({super.key});

  @override
  State<StorageSection> createState() => _StorageSectionState();
}

class _StorageSectionState extends State<StorageSection> {
  StorageReport? _report;
  bool _busy = false;

  void _toast(String m) => ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(m)));

  String _clean(Object e) => e
      .toString()
      .replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '')
      .replaceFirst(RegExp(r'^AnyhowException\((.*)\)$', dotAll: true), r'$1');

  Future<void> _run(Future<void> Function() f) async {
    setState(() => _busy = true);
    try {
      await f();
    } catch (e) {
      if (mounted) _toast(_clean(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _check(AppServices s) => _run(() async {
        final r = await s.library.backend.checkStorage(s.settings.downloadDir);
        if (mounted) setState(() => _report = r);
      });

  Future<void> _clean0(AppServices s) => _run(() async {
        final n = await s.library.backend.cleanOrphanedParts(s.settings.downloadDir);
        _toast('Removed $n leftover partial file${n == 1 ? '' : 's'}.');
        final r = await s.library.backend.checkStorage(s.settings.downloadDir);
        if (mounted) setState(() => _report = r);
      });

  Future<void> _backup(AppServices s) => _run(() async {
        final stamp = DateTime.now().toIso8601String().replaceAll(':', '-').split('.').first;
        final String dest;
        if (Platform.isWindows) {
          final dir = await FilePicker.pickDirectory(dialogTitle: 'Choose a folder for the backup');
          if (dir == null) return;
          dest = p.join(dir.toFilePath(), 'pmh-backup-$stamp.db');
        } else {
          dest = p.join(s.settings.downloadDir, 'Backups', 'pmh-backup-$stamp.db');
          await Directory(p.dirname(dest)).create(recursive: true);
        }
        await s.library.backend.backupDatabase(dest);
        _toast('Backup saved to $dest');
      });

  Future<void> _restore(AppServices s) => _run(() async {
        final files = await FilePicker.pickFiles(dialogTitle: 'Choose a PMH backup');
        final path = files.isEmpty ? null : files.first.path;
        if (path == null || !mounted) return;
        final ok = await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: const Text('Restore this backup?'),
            content: const Text(
                'Downloads list, library, playlists, history and settings will be replaced the next time the app starts. '
                'Your media files are not changed. The current database is kept as a separate file.'),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
              FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Restore on restart')),
            ],
          ),
        );
        if (ok != true) return;
        await s.library.backend.scheduleRestore(path);
        _toast('Backup verified. Restart the app to finish restoring.');
      });

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    final r = _report;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ListTile(
          leading: const Icon(Icons.health_and_safety_outlined),
          title: const Text('Check storage'),
          subtitle: Text(r == null
              ? 'Look for missing files and leftover partial downloads. Nothing is changed.'
              : [
                  r.databaseOk ? 'Database OK (schema v${r.schemaVersion})' : 'Database integrity problem detected',
                  '${r.missingDownloadFiles} finished downloads missing',
                  '${r.missingLibraryFiles} library files missing',
                  '${r.orphanedPartFiles.length} leftover partial files (${formatBytes(r.orphanedBytes.toInt())})',
                ].join('\n')),
          isThreeLine: r != null,
          trailing: OutlinedButton(onPressed: _busy ? null : () => _check(s), child: const Text('Check')),
        ),
        if (r != null && r.orphanedPartFiles.isNotEmpty)
          ListTile(
            leading: const Icon(Icons.cleaning_services_outlined),
            title: const Text('Remove leftover partial files'),
            subtitle: const Text('Only .part files that no download refers to are deleted.'),
            trailing: OutlinedButton(onPressed: _busy ? null : () => _clean0(s), child: const Text('Remove')),
          ),
        ListTile(
          leading: const Icon(Icons.backup_outlined),
          title: const Text('Back up app data'),
          subtitle: const Text('Saves downloads list, library, playlists, bookmarks and settings. Media files are not included.'),
          trailing: OutlinedButton(onPressed: _busy ? null : () => _backup(s), child: const Text('Back up')),
        ),
        ListTile(
          leading: const Icon(Icons.settings_backup_restore),
          title: const Text('Restore from backup'),
          subtitle: const Text('The backup is checked first and applied on the next start.'),
          trailing: OutlinedButton(onPressed: _busy ? null : () => _restore(s), child: const Text('Restore')),
        ),
        if (_busy) const LinearProgressIndicator(),
      ],
    );
  }
}
