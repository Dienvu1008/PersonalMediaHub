import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:pmh_app/features/library/library_service.dart';
import 'package:pmh_app/features/player/player_controller.dart';
import 'support/fakes.dart';

MediaItem item(int id, {int positionMs = 0, int? durationMs, bool missing = false}) =>
    fakeItem(id, positionMs: positionMs, durationMs: durationMs, missing: missing);


void main() {
  late FakeEngine engine;
  late FakeLibraryBackend backend;
  late PlayerController c;

  setUp(() {
    engine = FakeEngine();
    backend = FakeLibraryBackend();
    c = PlayerController(engine, LibraryService(backend), random: Random(1));
  });

  tearDown(() => c.dispose());

  test('plays a queue from the chosen index and skips missing files', () async {
    await c.playQueue([item(1), item(2, missing: true), item(3)], startIndex: 2);
    expect(c.current!.id, 3);
    expect(c.queue.map((e) => e.id), [1, 3]);
    expect(engine.opened.last, '/m/3.mp3');
  });

  test('next/previous walk the queue and stop at the ends without repeat', () async {
    await c.playQueue([item(1), item(2), item(3)]);
    expect(c.hasNext, isTrue);
    await c.next();
    await c.next();
    expect(c.current!.id, 3);
    expect(c.hasNext, isFalse);
    await c.next(); // no-op at the end
    expect(c.current!.id, 3);
    await c.previous();
    expect(c.current!.id, 2);
  });

  test('previous restarts the track when it has played for a while', () async {
    await c.playQueue([item(1), item(2)], startIndex: 1);
    engine.pos.add(const Duration(seconds: 10));
    await Future<void>.delayed(Duration.zero);
    await c.previous();
    expect(c.current!.id, 2);
    expect(engine.seeks.last, Duration.zero);
  });

  test('repeat all wraps around; repeat one replays the same item', () async {
    await c.playQueue([item(1), item(2)], startIndex: 1);
    c.repeat = QueueRepeat.all;
    await c.next();
    expect(c.current!.id, 1);

    c.repeat = QueueRepeat.one;
    engine.completedC.add(true);
    await Future<void>.delayed(const Duration(milliseconds: 10));
    expect(c.current!.id, 1);
    expect(engine.seeks.last, Duration.zero);
  });

  test('completion advances to the next item, and stops after the last', () async {
    await c.playQueue([item(1), item(2)]);
    engine.completedC.add(true);
    await Future<void>.delayed(const Duration(milliseconds: 10));
    expect(c.current!.id, 2);
    engine.completedC.add(true);
    await Future<void>.delayed(const Duration(milliseconds: 10));
    expect(c.isPlaying, isFalse);
    expect(backend.saved.where((s) => s.$2 == 0), isNotEmpty, reason: 'finished items reset to the start');
  });

  test('shuffle keeps the current item first and visits every item once', () async {
    await c.playQueue([for (var i = 1; i <= 6; i++) item(i)], startIndex: 2);
    await c.setShuffle(true);
    expect(c.current!.id, 3);
    final seen = <int>{c.current!.id};
    for (var i = 0; i < 5; i++) {
      await c.next();
      seen.add(c.current!.id);
    }
    expect(seen.length, 6);
    expect(c.hasNext, isFalse);
  });

  test('resumes from the saved position but not when nearly finished', () async {
    await c.playQueue([item(1, positionMs: 60000, durationMs: 200000)]);
    expect(engine.starts.last, const Duration(seconds: 60));
    await c.playQueue([item(2, positionMs: 198000, durationMs: 200000)]);
    expect(engine.starts.last, Duration.zero);
    await c.playQueue([item(3, positionMs: 2000, durationMs: 200000)]);
    expect(engine.starts.last, Duration.zero, reason: 'tiny offsets are not worth resuming');
  });

  test('position is persisted on pause', () async {
    await c.playQueue([item(7)]);
    engine.pos.add(const Duration(seconds: 42));
    await Future<void>.delayed(Duration.zero);
    await c.pause();
    await Future<void>.delayed(Duration.zero);
    expect(backend.saved.last, (7, 42000));
  });

  test('queue editing: play next, enqueue and remove', () async {
    await c.playQueue([item(1), item(2)]);
    await c.playNext(item(9));
    expect(c.queue.map((e) => e.id), [1, 9, 2]);
    await c.enqueue(item(10));
    expect(c.queue.map((e) => e.id), [1, 9, 2, 10]);
    await c.next();
    expect(c.current!.id, 9);
    await c.removeFromQueue(c.queue.indexWhere((e) => e.id == 2));
    expect(c.queue.map((e) => e.id), [1, 9, 10]);
    expect(c.current!.id, 9, reason: 'removing another item keeps the current one');
    await c.removeFromQueue(c.currentQueueIndex);
    expect(c.current!.id, 10);
  });

  test('volume and rate are clamped and forwarded', () async {
    await c.playQueue([item(1)]);
    await c.setVolume(3);
    await c.setRate(0.1);
    expect(engine.volume, 1.0);
    expect(engine.rate, 0.25);
  });

  test('engine errors are surfaced', () async {
    await c.playQueue([item(1)]);
    engine.errorsC.add('Failed to open file');
    await Future<void>.delayed(Duration.zero);
    expect(c.error, 'Failed to open file');
  });
}
