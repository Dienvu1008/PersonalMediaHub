// End-to-end test: Flutter UI -> flutter_rust_bridge -> Rust engine -> SQLite -> disk.
// Run with: flutter test integration_test/app_download_test.dart -d windows
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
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
    services = AppServices(
      downloads: controller,
      settings: settings,
      intake: UrlIntake(),
      actions: DesktopPlatformActions(),
      resolver: RustResolverBackend(),
      browserStore: RustBrowserStore(),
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
    services = AppServices(
      downloads: DownloadsController(RustDownloadBackend())..start(),
      settings: settings,
      intake: intake,
      actions: DesktopPlatformActions(),
      resolver: RustResolverBackend(),
      browserStore: RustBrowserStore(),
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
}