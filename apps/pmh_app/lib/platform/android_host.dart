import 'package:flutter/services.dart';

import '../core/format.dart';
import '../core/platform_actions.dart';
import '../core/url_intake.dart';
import '../features/downloader/downloads_controller.dart';

/// Bridge to the Kotlin side (`MainActivity`, `DownloadService`).
class AndroidHost extends PlatformActions {
  AndroidHost({MethodChannel? channel})
      : _ch = channel ?? const MethodChannel('pmh/android');

  final MethodChannel _ch;

  /// Receives URLs shared from other apps (share sheet, `pmh://` links) and
  /// forwards them to the common [UrlIntake].
  Future<void> attachIntake(UrlIntake intake) async {
    _ch.setMethodCallHandler((call) async {
      if (call.method == 'onIntake') {
        intake.submit(call.arguments as String?, IntakeSource.shareIntent);
      }
    });
    final initial = await _ch.invokeMethod<String>('getInitialIntake');
    intake.submit(initial, IntakeSource.shareIntent);
  }

  Future<void> requestNotificationPermission() =>
      _ch.invokeMethod('requestNotificationPermission');

  @override
  Future<bool> openFile(String path) async =>
      (await _ch.invokeMethod<bool>('openFile', {'path': path})) ?? false;

  /// Android has no "select in folder"; the caller shows an explanation instead.
  @override
  Future<bool> revealInFolder(String path) async => false;

  @override
  String get revealUnavailableMessage =>
      'Android does not open folders. Use Save to device to copy the file to Music, Movies, Pictures or Downloads.';

  @override
  bool get supportsExport => true;

  /// Copies a finished file to Music / Movies / Pictures / Download (MediaStore).
  @override
  Future<bool> exportToShared(String path, {String? name}) async =>
      (await _ch.invokeMethod<bool>('exportToShared', {'path': path, 'name': name})) ??
      false;

  /// Keeps the download foreground service in sync with the engine's state.
  /// Starts it when something is downloading, updates the notification, stops it when idle.
  Future<void> syncService(DownloadsController c) async {
    final active = c.itemsFor(DownloadTab.active);
    if (active.isEmpty) {
      await _ch.invokeMethod('stopService');
      return;
    }
    var done = BigInt.zero;
    var total = BigInt.zero;
    var knownTotals = true;
    for (final d in active) {
      done += d.downloadedBytes;
      if (d.totalBytes == null) {
        knownTotals = false;
      } else {
        total += d.totalBytes!;
      }
    }
    final progress =
        knownTotals && total > BigInt.zero ? (done * BigInt.from(100) ~/ total).toInt() : -1;
    final title = active.length == 1 ? active.first.fileName : '${active.length} downloads';
    await _ch.invokeMethod('updateService', {
      'title': title,
      'text': '${formatSpeed(c.totalSpeed)} • ${formatBytes(done.toInt())}',
      'progress': progress,
    });
  }

  /// Wires [DownloadsController] changes to the service, throttled to one update per second.
  /// Returns a function that detaches the binding.
  VoidCallback bindService(DownloadsController c) {
    var last = DateTime.fromMillisecondsSinceEpoch(0);
    var wasActive = false;
    void listener() {
      final active = c.countFor(DownloadTab.active) > 0;
      final now = DateTime.now();
      if (active != wasActive || now.difference(last) > const Duration(seconds: 1)) {
        wasActive = active;
        last = now;
        syncService(c).catchError((_) {});
      }
    }

    c.addListener(listener);
    return () => c.removeListener(listener);
  }
}