import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';

import '../../app/services.dart';
import 'storage_section.dart';

class SettingsPage extends StatelessWidget {
  const SettingsPage({super.key});

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return ListenableBuilder(
      listenable: s.settings,
      builder: (context, _) {
        final st = s.settings;
        final canPickFolder = Platform.isWindows;
        return Scaffold(
          appBar: AppBar(title: const Text('Settings')),
          body: ListView(
            children: [
              const _Header('Downloads'),
              ListTile(
                leading: const Icon(Icons.folder),
                title: const Text('Download folder'),
                subtitle: Text(st.downloadDir),
                trailing: canPickFolder
                    ? OutlinedButton(
                        onPressed: () async {
                          final uri = await FilePicker.pickDirectory(
                              dialogTitle: 'Choose download folder');
                          if (uri != null) await st.setDownloadDir(uri.toFilePath());
                        },
                        child: const Text('Change'),
                      )
                    : null,
                isThreeLine: !canPickFolder,
              ),
              ListTile(
                leading: const Icon(Icons.swap_vert),
                title: const Text('Simultaneous downloads'),
                subtitle: Slider(
                  value: st.maxConcurrent.toDouble(),
                  min: 1,
                  max: 8,
                  divisions: 7,
                  label: '${st.maxConcurrent}',
                  onChanged: (v) async {
                    await st.setMaxConcurrent(v.round());
                    await s.applyEngineSettings?.call(st);
                  },
                ),
                trailing: Text('${st.maxConcurrent}'),
              ),
              ListTile(
                leading: const Icon(Icons.speed),
                title: const Text('Speed limit'),
                subtitle: Text(st.speedLimitKbps == 0
                    ? 'Unlimited'
                    : '${st.speedLimitKbps} KB/s'),
                trailing: DropdownButton<int>(
                  value: const [0, 256, 512, 1024, 2048, 5120].contains(st.speedLimitKbps)
                      ? st.speedLimitKbps
                      : 0,
                  items: const [
                    DropdownMenuItem(value: 0, child: Text('Unlimited')),
                    DropdownMenuItem(value: 256, child: Text('256 KB/s')),
                    DropdownMenuItem(value: 512, child: Text('512 KB/s')),
                    DropdownMenuItem(value: 1024, child: Text('1 MB/s')),
                    DropdownMenuItem(value: 2048, child: Text('2 MB/s')),
                    DropdownMenuItem(value: 5120, child: Text('5 MB/s')),
                  ],
                  onChanged: (v) async {
                    if (v == null) return;
                    await st.setSpeedLimitKbps(v);
                    await s.applyEngineSettings?.call(st);
                  },
                ),
              ),
              if (canPickFolder)
                ListTile(
                  leading: const Icon(Icons.movie_filter_outlined),
                  title: const Text('FFmpeg folder (Media Studio)'),
                  subtitle: Text(st.ffmpegDir ?? 'Automatic: app folder, then PATH'),
                  trailing: Wrap(spacing: 8, children: [
                    if (st.ffmpegDir != null) TextButton(onPressed: () => st.setFfmpegDir(null), child: const Text('Reset')),
                    OutlinedButton(
                      onPressed: () async {
                        final uri = await FilePicker.pickDirectory(dialogTitle: 'Folder containing ffmpeg.exe and ffprobe.exe');
                        if (uri != null) await st.setFfmpegDir(uri.toFilePath());
                      },
                      child: const Text('Change'),
                    ),
                  ]),
                ),
              const _Header('Appearance'),
              ListTile(
                leading: const Icon(Icons.brightness_6),
                title: const Text('Theme'),
                trailing: SegmentedButton<ThemeMode>(
                  segments: const [
                    ButtonSegment(value: ThemeMode.system, label: Text('System')),
                    ButtonSegment(value: ThemeMode.light, label: Text('Light')),
                    ButtonSegment(value: ThemeMode.dark, label: Text('Dark')),
                  ],
                  selected: {st.themeMode},
                  onSelectionChanged: (v) => st.setThemeMode(v.first),
                ),
              ),
              const _Header('Storage and backup'),
              const StorageSection(),
              const _Header('About'),
              const ListTile(
                leading: Icon(Icons.info_outline),
                title: Text('Personal Media Hub'),
                subtitle: Text(
                    'Local-first. Your downloads, library and settings stay on this device.'),
              ),
            ],
          ),
        );
      },
    );
  }
}

class _Header extends StatelessWidget {
  const _Header(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 20, 16, 4),
        child: Text(text,
            style: Theme.of(context)
                .textTheme
                .titleSmall
                ?.copyWith(color: Theme.of(context).colorScheme.primary)),
      );
}
