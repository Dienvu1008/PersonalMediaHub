import 'dart:async';

import 'package:flutter/foundation.dart';

import 'download_backend.dart';

enum DownloadTab { active, queue, completed, failed, history }

bool isActiveState(DownloadState s) =>
    s == DownloadState.downloading ||
    s == DownloadState.retrying ||
    s == DownloadState.verifying ||
    s == DownloadState.resolving;

bool isQueuedState(DownloadState s) =>
    s == DownloadState.queued ||
    s == DownloadState.pending ||
    s == DownloadState.awaitingSelection ||
    s == DownloadState.paused ||
    s == DownloadState.interrupted;

bool isFinishedState(DownloadState s) =>
    s == DownloadState.completed ||
    s == DownloadState.failed ||
    s == DownloadState.cancelled;

bool belongsToTab(DownloadView d, DownloadTab tab) {
  switch (tab) {
    case DownloadTab.active:
      return isActiveState(d.state);
    case DownloadTab.queue:
      return isQueuedState(d.state);
    case DownloadTab.completed:
      return d.state == DownloadState.completed;
    case DownloadTab.failed:
      return d.state == DownloadState.failed ||
          d.state == DownloadState.cancelled;
    case DownloadTab.history:
      return isFinishedState(d.state);
  }
}

class DownloadsController extends ChangeNotifier {
  DownloadsController(this.backend);

  final DownloadBackend backend;
  StreamSubscription<List<DownloadView>>? _sub;
  List<DownloadView> _items = const [];
  String? lastError;
  bool _started = false;
  final _finished = StreamController<DownloadView>.broadcast();
  Map<String, DownloadState>? _lastStates;

  /// Emits when a job newly reaches Completed or Failed (not for history loaded at startup).
  Stream<DownloadView> get finished => _finished.stream;
  bool get started => _started;

  List<DownloadView> get items => _items;

  List<DownloadView> itemsFor(DownloadTab tab) =>
      _items.where((d) => belongsToTab(d, tab)).toList();

  int countFor(DownloadTab tab) => itemsFor(tab).length;

  double get totalSpeed => _items
      .where((d) => isActiveState(d.state))
      .fold(0.0, (a, d) => a + d.speedBps);

  void start() {
    if (_started) return;
    _started = true;
    _sub = backend.watch().listen((list) {
      _detectFinished(list);
      _items = list;
      notifyListeners();
    }, onError: (Object e) {
      lastError = e.toString();
      notifyListeners();
    });
  }

  void _detectFinished(List<DownloadView> list) {
    final prev = _lastStates;
    _lastStates = {for (final d in list) d.id: d.state};
    if (prev == null) return;
    for (final d in list) {
      final before = prev[d.id];
      if (before == null || before == d.state) continue;
      if (d.state == DownloadState.completed || d.state == DownloadState.failed) {
        _finished.add(d);
      }
    }
  }

  Future<T?> _guard<T>(Future<T> Function() f) async {
    try {
      lastError = null;
      return await f();
    } catch (e) {
      lastError = _clean(e);
      notifyListeners();
      return null;
    }
  }

  static String _clean(Object e) {
    final s = e.toString();
    return s.replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '');
  }

  Future<AddResult?> add(String url, String destDir,
          {String? fileName, bool allowDuplicate = false, int priority = 1}) =>
      _guard(() => backend.add(url, destDir,
          fileName: fileName,
          allowDuplicate: allowDuplicate,
          priority: priority));

  Future<void> pause(String id) => _guard(() => backend.pause(id));
  Future<void> resume(String id) => _guard(() => backend.resume(id));
  Future<void> cancel(String id) => _guard(() => backend.cancel(id));
  Future<void> retry(String id) => _guard(() => backend.retry(id));
  Future<void> remove(String id, {bool deleteFile = false}) =>
      _guard(() => backend.remove(id, deleteFile: deleteFile));
  Future<void> setPriority(String id, int p) =>
      _guard(() => backend.setPriority(id, p));

  Future<void> pauseAll() async {
    for (final d in _items.where((d) =>
        isActiveState(d.state) || d.state == DownloadState.queued)) {
      await pause(d.id);
    }
  }

  Future<void> resumeAll() async {
    for (final d in _items.where((d) =>
        d.state == DownloadState.paused ||
        d.state == DownloadState.interrupted)) {
      await resume(d.id);
    }
  }

  Future<void> clearHistory() async {
    for (final d in _items.where((d) => isFinishedState(d.state))) {
      await remove(d.id);
    }
  }

  @override
  void dispose() {
    _sub?.cancel();
    _finished.close();
    super.dispose();
  }
}
