import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../library/library_service.dart';

enum QueueRepeat { off, all, one }

/// Thin interface over the platform player (libmpv through media_kit in production).
abstract class PlayerEngine {
  Stream<Duration> get position;
  Stream<Duration> get duration;
  Stream<bool> get playing;
  Stream<bool> get completed;
  Stream<String> get errors;
  Future<void> open(String path, {Duration start = Duration.zero, bool play = true});
  Future<void> play();
  Future<void> pause();
  Future<void> seek(Duration to);
  Future<void> setVolume(double v); // 0..1
  Future<void> setRate(double r);
  Future<void> stop();
  Future<void> dispose();

  /// Video output for the current item, or null for engines without video.
  Widget? buildVideoSurface(BuildContext context) => null;
}

/// Queue, shuffle/repeat and position persistence on top of a [PlayerEngine].
class PlayerController extends ChangeNotifier {
  PlayerController(this.engine, this.library, {Random? random}) : _random = random ?? Random() {
    _subs.addAll([
      engine.position.listen((p) {
        _position = p;
        _maybePersist();
        notifyListeners();
      }),
      engine.duration.listen((d) {
        _duration = d;
        notifyListeners();
      }),
      engine.playing.listen((p) {
        _playing = p;
        if (!p) _persist();
        notifyListeners();
      }),
      engine.completed.listen((done) {
        if (done) _onCompleted();
      }),
      engine.errors.listen((e) {
        error = e;
        notifyListeners();
      }),
    ]);
  }

  final PlayerEngine engine;
  final LibraryService library;
  final Random _random;
  final _subs = <StreamSubscription<dynamic>>[];

  List<MediaItem> _queue = [];
  List<int> _order = []; // indices into _queue in play order
  int _cursor = -1; // position within _order
  Duration _position = Duration.zero;
  Duration _duration = Duration.zero;
  bool _playing = false;
  bool shuffle = false;
  QueueRepeat repeat = QueueRepeat.off;
  double volume = 1.0;
  double rate = 1.0;
  String? error;
  DateTime _lastPersist = DateTime.fromMillisecondsSinceEpoch(0);

  List<MediaItem> get queue => List.unmodifiable(_queue);
  int get currentQueueIndex => _cursor < 0 || _cursor >= _order.length ? -1 : _order[_cursor];
  MediaItem? get current => currentQueueIndex < 0 ? null : _queue[currentQueueIndex];
  Duration get position => _position;
  Duration get duration => _duration;
  bool get isPlaying => _playing;
  bool get hasNext => _queue.isNotEmpty && (repeat != QueueRepeat.off || _cursor < _order.length - 1);
  bool get hasPrevious => _queue.isNotEmpty && (repeat != QueueRepeat.off || _cursor > 0 || _position > const Duration(seconds: 3));

  /// Replace the queue and start at [startIndex].
  Future<void> playQueue(List<MediaItem> items, {int startIndex = 0}) async {
    final playable = <MediaItem>[];
    var start = 0;
    for (var i = 0; i < items.length; i++) {
      if (items[i].missing) continue;
      if (i == startIndex) start = playable.length;
      playable.add(items[i]);
    }
    if (playable.isEmpty) return;
    _queue = playable;
    _rebuildOrder(first: start);
    await _openCurrent();
  }

  Future<void> playOne(MediaItem item) => playQueue([item]);

  /// Appends to the queue (or starts playback if nothing is queued).
  Future<void> enqueue(MediaItem item) async {
    if (_queue.isEmpty) return playOne(item);
    _queue = [..._queue, item];
    _order.add(_queue.length - 1);
    notifyListeners();
  }

  /// Inserts right after the current item.
  Future<void> playNext(MediaItem item) async {
    if (_queue.isEmpty) return playOne(item);
    final insertAt = currentQueueIndex + 1;
    final cur = current;
    _queue = [..._queue]..insert(insertAt, item);
    _rebuildOrder(first: _queue.indexOf(cur!));
    notifyListeners();
  }

  Future<void> removeFromQueue(int queueIndex) async {
    if (queueIndex < 0 || queueIndex >= _queue.length) return;
    final removingCurrent = queueIndex == currentQueueIndex;
    final cur = current;
    _queue = [..._queue]..removeAt(queueIndex);
    if (_queue.isEmpty) {
      await stop();
      return;
    }
    if (removingCurrent) {
      _rebuildOrder(first: min(queueIndex, _queue.length - 1));
      await _openCurrent();
    } else {
      _rebuildOrder(first: _queue.indexOf(cur!));
      notifyListeners();
    }
  }

  Future<void> jumpTo(int queueIndex) async {
    final pos = _order.indexOf(queueIndex);
    if (pos < 0) return;
    _cursor = pos;
    await _openCurrent();
  }

  void _rebuildOrder({required int first}) {
    final n = _queue.length;
    if (shuffle) {
      final rest = [for (var i = 0; i < n; i++) if (i != first) i]..shuffle(_random);
      _order = [first, ...rest];
      _cursor = 0;
    } else {
      _order = List.generate(n, (i) => i);
      _cursor = first;
    }
  }

  Future<void> _openCurrent() async {
    final m = current;
    if (m == null) return;
    error = null;
    // Resume where the user left off unless they had (almost) finished.
    var start = Duration(milliseconds: m.positionMs.toInt());
    final total = m.durationMs;
    if (total != null && start.inMilliseconds > total.toInt() - 5000) start = Duration.zero;
    if (start < const Duration(seconds: 5)) start = Duration.zero;
    _position = start;
    _duration = m.durationMs == null ? Duration.zero : Duration(milliseconds: m.durationMs!.toInt());
    notifyListeners();
    await engine.open(m.path, start: start);
    await engine.setVolume(volume);
    await engine.setRate(rate);
  }

  Future<void> togglePlay() async {
    if (current == null) return;
    _playing ? await engine.pause() : await engine.play();
  }

  Future<void> pause() => engine.pause();
  Future<void> play() => engine.play();

  Future<void> seek(Duration to) async {
    final clamped = to < Duration.zero ? Duration.zero : (_duration > Duration.zero && to > _duration ? _duration : to);
    await engine.seek(clamped);
    _position = clamped;
    notifyListeners();
  }

  Future<void> next() async {
    if (_queue.isEmpty) return;
    if (_cursor < _order.length - 1) {
      _cursor++;
    } else if (repeat != QueueRepeat.off) {
      if (shuffle) _rebuildOrder(first: _random.nextInt(_queue.length));
      _cursor = 0;
    } else {
      return;
    }
    await _openCurrent();
  }

  Future<void> previous() async {
    if (_queue.isEmpty) return;
    // Like most players: restart the track if it has been playing for a while.
    if (_position > const Duration(seconds: 3) || (_cursor == 0 && repeat == QueueRepeat.off)) {
      await seek(Duration.zero);
      return;
    }
    _cursor = _cursor > 0 ? _cursor - 1 : _order.length - 1;
    await _openCurrent();
  }

  Future<void> setShuffle(bool on) async {
    shuffle = on;
    if (_queue.isNotEmpty) {
      final cur = currentQueueIndex;
      _rebuildOrder(first: cur);
    }
    notifyListeners();
  }

  void cycleRepeat() {
    repeat = QueueRepeat.values[(repeat.index + 1) % QueueRepeat.values.length];
    notifyListeners();
  }

  Future<void> setVolume(double v) async {
    volume = v.clamp(0.0, 1.0);
    await engine.setVolume(volume);
    notifyListeners();
  }

  Future<void> setRate(double r) async {
    rate = r.clamp(0.25, 3.0);
    await engine.setRate(rate);
    notifyListeners();
  }

  Future<void> stop() async {
    await _persist();
    await engine.stop();
    _queue = [];
    _order = [];
    _cursor = -1;
    _position = Duration.zero;
    _duration = Duration.zero;
    _playing = false;
    notifyListeners();
  }

  Future<void> _onCompleted() async {
    final m = current;
    if (m != null) {
      // Finished items restart from the beginning next time.
      unawaited(library.backend.savePosition(m.id, 0, _duration.inMilliseconds));
    }
    if (repeat == QueueRepeat.one) {
      await engine.seek(Duration.zero);
      await engine.play();
      return;
    }
    if (_cursor < _order.length - 1 || repeat == QueueRepeat.all) {
      await next();
    } else {
      _playing = false;
      notifyListeners();
    }
  }

  void _maybePersist() {
    if (DateTime.now().difference(_lastPersist) >= const Duration(seconds: 5)) {
      _persist();
    }
  }

  Future<void> _persist() async {
    final m = current;
    if (m == null) return;
    _lastPersist = DateTime.now();
    try {
      await library.backend.savePosition(
        m.id,
        _position.inMilliseconds,
        _duration > Duration.zero ? _duration.inMilliseconds : null,
      );
    } catch (_) {
      // Persistence failure must never interrupt playback.
    }
  }

  @override
  void dispose() {
    for (final s in _subs) {
      s.cancel();
    }
    engine.dispose();
    super.dispose();
  }
}
