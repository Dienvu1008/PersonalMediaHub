import 'package:flutter/material.dart';

import '../src/rust/api/downloader.dart' as rust;

abstract class SettingsBackend {
  Future<String?> get(String key);
  Future<void> set(String key, String value);
}

class RustSettingsBackend implements SettingsBackend {
  @override
  Future<String?> get(String key) => rust.getSetting(key: key);
  @override
  Future<void> set(String key, String value) =>
      rust.setSetting(key: key, value: value);
}

class MemorySettingsBackend implements SettingsBackend {
  final Map<String, String> data = {};
  @override
  Future<String?> get(String key) async => data[key];
  @override
  Future<void> set(String key, String value) async => data[key] = value;
}

/// Typed, observable application settings persisted in SQLite.
class AppSettings extends ChangeNotifier {
  AppSettings(this._backend, {required this.defaultDownloadDir});

  final SettingsBackend _backend;
  final String defaultDownloadDir;

  static const kDownloadDir = 'download_dir';
  static const kThemeMode = 'theme_mode';
  static const kMaxConcurrent = 'max_concurrent';
  static const kSpeedLimitKbps = 'speed_limit_kbps';
  static const kFfmpegDir = 'ffmpeg_dir';

  String? _ffmpegDir;

  /// Folder containing ffmpeg/ffprobe; empty means app folder, then PATH.
  String? get ffmpegDir => _ffmpegDir;

  Future<void> setFfmpegDir(String? dir) async {
    _ffmpegDir = (dir == null || dir.trim().isEmpty) ? null : dir.trim();
    await _backend.set(kFfmpegDir, _ffmpegDir ?? '');
    notifyListeners();
  }

  String? _downloadDir;
  ThemeMode _themeMode = ThemeMode.system;
  int _maxConcurrent = 3;
  int _speedLimitKbps = 0;

  String get downloadDir => _downloadDir ?? defaultDownloadDir;
  ThemeMode get themeMode => _themeMode;
  int get maxConcurrent => _maxConcurrent;

  /// 0 = unlimited.
  int get speedLimitKbps => _speedLimitKbps;

  Future<void> load() async {
    _downloadDir = await _backend.get(kDownloadDir);
    final ff = await _backend.get(kFfmpegDir);
    _ffmpegDir = (ff == null || ff.isEmpty) ? null : ff;
    final tm = await _backend.get(kThemeMode);
    _themeMode = ThemeMode.values.firstWhere((m) => m.name == tm,
        orElse: () => ThemeMode.system);
    _maxConcurrent =
        (int.tryParse(await _backend.get(kMaxConcurrent) ?? '') ?? 3)
            .clamp(1, 8);
    _speedLimitKbps =
        (int.tryParse(await _backend.get(kSpeedLimitKbps) ?? '') ?? 0)
            .clamp(0, 10000000);
    notifyListeners();
  }

  Future<void> setDownloadDir(String dir) async {
    _downloadDir = dir;
    await _backend.set(kDownloadDir, dir);
    notifyListeners();
  }

  Future<void> setThemeMode(ThemeMode m) async {
    _themeMode = m;
    await _backend.set(kThemeMode, m.name);
    notifyListeners();
  }

  Future<void> setMaxConcurrent(int n) async {
    _maxConcurrent = n.clamp(1, 8);
    await _backend.set(kMaxConcurrent, '$_maxConcurrent');
    notifyListeners();
  }

  Future<void> setSpeedLimitKbps(int kbps) async {
    _speedLimitKbps = kbps.clamp(0, 10000000);
    await _backend.set(kSpeedLimitKbps, '$_speedLimitKbps');
    notifyListeners();
  }
}
