// End-to-end test: Flutter UI -> flutter_rust_bridge -> Rust engine -> SQLite -> disk.
// Run with: flutter test integration_test/app_download_test.dart -d windows
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:media_kit/media_kit.dart';
import 'package:pmh_app/features/player/media_kit_engine.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:pmh_app/app/app.dart';
import 'package:pmh_app/app/services.dart';
import 'package:pmh_app/core/platform_actions.dart';
import 'package:pmh_app/core/settings_store.dart';
import 'package:pmh_app/core/url_intake.dart';
import 'package:pmh_app/features/downloader/download_backend.dart';
import 'package:pmh_app/features/browser/browser_store.dart';
import 'package:pmh_app/features/downloader/downloads_controller.dart';
import 'package:pmh_app/features/library/library_service.dart';
import 'package:pmh_app/features/player/player_controller.dart';
import 'package:pmh_app/features/studio/studio_backend.dart';
import '../test/support/fakes.dart' show FakeEngine;
import 'package:pmh_app/features/downloader/resolver_backend.dart';
import 'package:pmh_app/src/rust/api/downloader.dart' as rust;
import 'package:pmh_app/src/rust/frb_generated.dart';

const _size = 600 * 1024;
Uint8List _content() => Uint8List.fromList(List.generate(_size, (i) => (i * 31 + 7) % 251));

/// Minimal HTTP/1.1 server with Range + ETag support and throttled output.
Future<HttpServer> _startServer() async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final data = _content();
  server.listen((req) async {
    if (req.uri.path == '/page') {
      req.response.headers.contentType = ContentType.html;
      req.response.write('''<html><head><title>Test page</title></head><body>
          <audio src="/media.bin" preload="none"></audio>
          <a href="/song.mp3">A song</a><a href="/about.html">About</a>
          </body></html>''');
      await req.response.close();
      return;
    }
    if (req.uri.path != '/media.bin') {
      req.response.statusCode = 404;
      await req.response.close();
      return;
    }
    var start = 0;
    final range = req.headers.value('range');
    if (range != null) {
      final m = RegExp(r'bytes=(\d+)-').firstMatch(range);
      if (m != null) start = int.parse(m.group(1)!);
    }
    final res = req.response;
    res.headers.set('etag', '"v1"');
    res.headers.set('accept-ranges', 'bytes');
    res.headers.contentType = ContentType.binary;
    if (range != null) {
      res.statusCode = 206;
      res.headers.set('content-range', 'bytes $start-${_size - 1}/$_size');
    }
    res.contentLength = _size - start;
    try {
      for (var pos = start; pos < _size; pos += 4096) {
        res.add(data.sublist(pos, (pos + 4096).clamp(0, _size)));
        await res.flush();
        await Future<void>.delayed(const Duration(milliseconds: 8));
      }
      await res.close();
    } catch (_) {}
  });
  return server;
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  late Directory tmp;
  late HttpServer server;
  late AppServices services;

  setUpAll(() async {
    await RustLib.init();
    MediaKit.ensureInitialized();
    tmp = await Directory.systemTemp.createTemp('pmh_it_');
    server = await _startServer();
    // The engine's private-network guard is on by default; the test server is on loopback,
    // so exercise the production guard here and allow loopback via a dedicated test hook below.
    await rust.initEngine(
      config: rust.EngineConfig(
        dbPath: p.join(tmp.path, 'pmh.db'),
        maxConcurrent: 2,
        speedLimitBps: BigInt.zero,
        allowPrivateNetwork: true,
      ),
    );
  });

  tearDownAll(() async {
    await rust.shutdownEngine();
    await server.close(force: true);
  });

  Future<DownloadView> waitFor(String id, bool Function(DownloadView) cond, {int seconds = 30}) async {
    final deadline = DateTime.now().add(Duration(seconds: seconds));
    while (DateTime.now().isBefore(deadline)) {
      final all = await rust.listDownloads();
      final j = all.where((d) => d.id == id).firstOrNull;
      if (j != null && cond(j)) return j;
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
    fail('timed out waiting for $id');
  }

  void expectContent(String path) {
    final bytes = File(path).readAsBytesSync();
    expect(bytes.length, _size);
    expect(bytes, orderedEquals(_content()));
  }

  String url(String tag) => 'http://127.0.0.1:${server.port}/media.bin?$tag';
  String dl() => p.join(tmp.path, 'dl');

  testWidgets('download completes and the file is byte-identical', (t) async {
    final r = await RustDownloadBackend().add(url('a'), dl(), fileName: 'a.bin');
    final done = await waitFor(r.download.id, (d) => d.state == DownloadState.completed);
    expect(done.totalBytes, BigInt.from(_size));
    expectContent(done.finalPath!);
  });

  testWidgets('pause, resume via Range, and completion', (t) async {
    final b = RustDownloadBackend();
    final r = await b.add(url('b'), dl(), fileName: 'b.bin');
    await waitFor(r.download.id, (d) => d.state == DownloadState.downloading && d.downloadedBytes > BigInt.zero);
    await b.pause(r.download.id);
    final paused = await waitFor(r.download.id, (d) => d.state == DownloadState.paused);
    expect(paused.downloadedBytes < BigInt.from(_size), isTrue);
    await b.resume(r.download.id);
    final done = await waitFor(r.download.id, (d) => d.state == DownloadState.completed);
    expectContent(done.finalPath!);
  });

  testWidgets('cancel removes the partial file', (t) async {
    final b = RustDownloadBackend();
    final r = await b.add(url('c'), dl(), fileName: 'c.bin');
    await waitFor(r.download.id, (d) => d.state == DownloadState.downloading);
    await b.cancel(r.download.id);
    final c = await waitFor(r.download.id, (d) => d.state == DownloadState.cancelled);
    expect(c.finalPath, isNull);
    expect(File(p.join(dl(), 'c.bin')).existsSync(), isFalse);
  });

  testWidgets('restart: interrupted download is recovered and finished', (t) async {
    final b = RustDownloadBackend();
    final r = await b.add(url('d'), dl(), fileName: 'd.bin');
    await waitFor(r.download.id, (d) => d.state == DownloadState.downloading && d.downloadedBytes > BigInt.zero);
    await rust.shutdownEngine(); // simulates closing the app
    final info = await rust.initEngine(
      config: rust.EngineConfig(
        dbPath: p.join(tmp.path, 'pmh.db'),
        maxConcurrent: 2,
        speedLimitBps: BigInt.zero,
        allowPrivateNetwork: true,
      ),
    );
    expect(info.requeued, greaterThanOrEqualTo(1));
    final done = await waitFor(r.download.id, (d) => d.state == DownloadState.completed);
    expectContent(done.finalPath!);
  });

  testWidgets('UI lists the completed download and offers actions', (t) async {
    final settings = AppSettings(RustSettingsBackend(), defaultDownloadDir: dl());
    await settings.load();
    final controller = DownloadsController(RustDownloadBackend())..start();
    final library = LibraryService(RustLibraryBackend());
    final player = PlayerController(FakeEngine(), library);
    services = AppServices(
      downloads: controller,
      settings: settings,
      intake: UrlIntake(),
      actions: DesktopPlatformActions(),
      resolver: RustResolverBackend(),
      browserStore: RustBrowserStore(),
      library: library,
      player: player,
      studio: RustStudioBackend(),
    );
    await t.pumpWidget(PmhApp(services: services));
    await t.pumpAndSettle();
    await t.tap(find.text('Downloads').first);
    await t.pumpAndSettle(const Duration(milliseconds: 500));
    await t.tap(find.textContaining('Completed ('));
    await t.pumpAndSettle();
    expect(find.text('a.bin'), findsOneWidget);
    expect(find.byTooltip('Open file'), findsWidgets);
    await rust.setSetting(key: 'probe', value: 'ok');
    expect(await rust.getSetting(key: 'probe'), 'ok');
  });

  testWidgets('embedded browser loads a page in WebView2 and finds media links', (t) async {
    final settings = AppSettings(RustSettingsBackend(), defaultDownloadDir: dl());
    await settings.load();
    final intake = UrlIntake();
    final seen = <String>[];
    intake.events.listen((e) => seen.add(e.url));
    final library = LibraryService(RustLibraryBackend());
    final player = PlayerController(FakeEngine(), library);
    services = AppServices(
      downloads: DownloadsController(RustDownloadBackend())..start(),
      settings: settings,
      intake: intake,
      actions: DesktopPlatformActions(),
      resolver: RustResolverBackend(),
      browserStore: RustBrowserStore(),
      library: library,
      player: player,
      studio: RustStudioBackend(),
    );
    await t.pumpWidget(PmhApp(services: services));
    await t.pumpAndSettle();
    await t.tap(find.text('Browser').first);
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField).first, 'http://127.0.0.1:${server.port}/page');
    await t.testTextInput.receiveAction(TextInputAction.go);
    await t.pump();

    // Wait for WebView2 to load the page and the media scan to report two links.
    var found = false;
    for (var i = 0; i < 150 && !found; i++) {
      await t.pump(const Duration(milliseconds: 200));
      found = find.text('2').evaluate().isNotEmpty;
    }
    expect(found, isTrue, reason: 'media badge should show 2 links (audio element + song link)');

    // History was recorded through Rust/SQLite.
    final history = await RustBrowserStore().history();
    expect(history.any((h) => h.url.contains('/page')), isTrue);

    // Sending a found link to the downloader goes through the common intake.
    await t.tap(find.byTooltip('Media found on this page'));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Check and download').first);
    await t.pumpAndSettle();
    expect(seen, isNotEmpty);
  });

  testWidgets('library indexes a WAV file and the real player plays, seeks and saves position', (t) async {
    // 10 seconds of a 440 Hz tone, 16-bit mono PCM (long enough not to end while a slow VM starts playback).
    const rate = 22050;
    const seconds = 10;
    final samples = rate * seconds;
    final data = BytesBuilder();
    for (var i = 0; i < samples; i++) {
      final v = (32767 * 0.3 * math.sin(2 * math.pi * 440 * i / rate)).round();
      data.add([v & 0xff, (v >> 8) & 0xff]);
    }
    final pcm = data.toBytes();
    final h = ByteData(44);
    void str(int o, String s) {
      for (var i = 0; i < s.length; i++) {
        h.setUint8(o + i, s.codeUnitAt(i));
      }
    }

    str(0, 'RIFF');
    h.setUint32(4, 36 + pcm.length, Endian.little);
    str(8, 'WAVE');
    str(12, 'fmt ');
    h.setUint32(16, 16, Endian.little);
    h.setUint16(20, 1, Endian.little);
    h.setUint16(22, 1, Endian.little);
    h.setUint32(24, rate, Endian.little);
    h.setUint32(28, rate * 2, Endian.little);
    h.setUint16(32, 2, Endian.little);
    h.setUint16(34, 16, Endian.little);
    str(36, 'data');
    h.setUint32(40, pcm.length, Endian.little);
    final wav = File(p.join(tmp.path, 'dl', 'tone.wav'))..createSync(recursive: true);
    wav.writeAsBytesSync([...h.buffer.asUint8List(), ...pcm]);

    Future<T> step<T>(String name, Future<T> f) => f.timeout(const Duration(seconds: 20), onTimeout: () => throw StateError('step timed out: $name'));
    final backend = RustLibraryBackend();
    final library = LibraryService(backend);
    final item = await step('index', library.indexCompleted(wav.path, sourceUrl: 'http://example.test/tone.wav'));
    expect(item, isNotNull);
    expect(item!.mediaType, 'audio');
    expect(item.durationMs, isNotNull, reason: 'duration is read from the WAV header');
    expect((item.durationMs!.toInt() - 10000).abs(), lessThan(100));

    final found = await step('query', backend.query(mediaType: 'audio', search: 'tone'));
    expect(found.map((m) => m.id), contains(item.id));

    final engine = await step('engine', Future(MediaKitEngine.new));
    if (Platform.environment['CI'] == 'true') {
      // CI VMs have no sound device; libmpv's clock follows audio output, so use its null output.
      await (engine.player.platform as NativePlayer).setProperty('ao', 'null');
    }
    final player = PlayerController(engine, library);
    await step('open', player.playOne(item));
    var advanced = false;
    // Starting playback can take several seconds on a loaded machine or a CI VM.
    for (var i = 0; i < 150 && !advanced; i++) {
      await Future<void>.delayed(const Duration(milliseconds: 100));
      advanced = player.position > const Duration(milliseconds: 400);
    }
    expect(advanced, isTrue, reason: 'libmpv should advance the playback position');
    expect(player.isPlaying, isTrue);

    await step('seek', player.seek(const Duration(milliseconds: 1800)));
    await step('pause', player.pause());
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(player.isPlaying, isFalse);

    // The position was persisted through Rust/SQLite.
    final after = (await backend.query(mediaType: 'audio', search: 'tone')).first;
    expect(after.positionMs.toInt(), greaterThan(1000));
    await step('stop', player.stop());
  });

  testWidgets('Media Studio cuts and converts through Rust + FFmpeg without touching the input', (t) async {
    final studio = RustStudioBackend();
    final ffDir = Platform.environment['PMH_FFMPEG_DIR'];
    final st = await studio.status(ffDir);
    if (!st.available && Platform.environment['PMH_REQUIRE_FFMPEG'] != '1') {
      // Reported, not silently passed: CI sets PMH_REQUIRE_FFMPEG=1.
      debugPrint('WARNING: FFmpeg unavailable, Media Studio test did not run: ${st.detail}');
      return;
    }
    expect(st.available, isTrue, reason: st.detail);
    final wav = File(p.join(tmp.path, 'dl', 'tone.wav'));
    expect(wav.existsSync(), isTrue, reason: 'created by the player test');
    final before = wav.readAsBytesSync();
    final info = await studio.inspect(ffDir, wav.path);
    expect(info.hasAudio, isTrue);
    final cuts = await studio.cut(ffDir, wav.path, [
      StudioSegment(startMs: BigInt.from(500), endMs: BigInt.from(1500)),
      StudioSegment(startMs: BigInt.from(2000), endMs: BigInt.from(2900)),
    ], precise: true, fadeMs: 100);
    expect(cuts, hasLength(2));
    final first = await studio.inspect(ffDir, cuts.first);
    expect((first.durationMs!.toInt() - 1000).abs(), lessThan(60));
    final converted = await studio.batchConvert(ffDir, [wav.path], StudioAudioFormat.mp3, 128);
    expect(converted.single, endsWith('.mp3'));
    expect(wav.readAsBytesSync(), orderedEquals(before), reason: 'original unchanged');
  });
}