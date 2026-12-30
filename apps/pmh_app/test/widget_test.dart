import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:pmh_app/app/app.dart';
import 'package:pmh_app/app/services.dart';
import 'package:pmh_app/core/platform_actions.dart';
import 'package:pmh_app/core/settings_store.dart';
import 'package:pmh_app/core/url_intake.dart';
import 'package:pmh_app/features/browser/browser_store.dart';
import 'package:pmh_app/features/downloader/download_backend.dart';
import 'package:pmh_app/features/downloader/downloads_controller.dart';
import 'package:pmh_app/features/player/player_controller.dart';
import 'package:pmh_app/features/downloader/resolver_backend.dart';
import 'package:pmh_app/features/library/library_service.dart';
import 'support/fakes.dart';
import 'package:pmh_app/features/studio/studio_backend.dart';

class FakeStudio implements StudioBackend {
  @override
  Future<StudioStatus> status(String? ffmpegDir) async => StudioStatus(available: false, detail: 'FFmpeg was not found.');
  @override
  noSuchMethod(Invocation i) => throw UnimplementedError('${i.memberName}');
}

DownloadView view(String id, DownloadState state,
        {int total = 1000, int done = 0, String? error, String? kind}) =>
    DownloadView(
      id: id,
      url: 'https://x.test/$id.mp3',
      fileName: '$id.mp3',
      destDir: '/dl',
      state: state,
      priority: 1,
      totalBytes: BigInt.from(total),
      downloadedBytes: BigInt.from(done),
      speedBps: state == DownloadState.downloading ? 2048 : 0,
      etaSecs: state == DownloadState.downloading ? BigInt.from(10) : null,
      errorKind: kind,
      errorMessage: error,
      attemptCount: 1,
      createdAtMs: 1,
      finalPath: state == DownloadState.completed ? '/dl/$id.mp3' : null,
    );

class FakeBackend implements DownloadBackend {
  final controller = StreamController<List<DownloadView>>.broadcast();
  final calls = <String>[];

  @override
  Stream<List<DownloadView>> watch() => controller.stream;
  @override
  Future<AddResult> add(String url, String destDir,
      {String? fileName, int priority = 1, bool allowDuplicate = false}) async {
    calls.add('add:$url');
    return AddResult(download: view('new', DownloadState.queued), duplicate: false);
  }

  @override
  Future<void> pause(String id) async => calls.add('pause:$id');
  @override
  Future<void> resume(String id) async => calls.add('resume:$id');
  @override
  Future<void> cancel(String id) async => calls.add('cancel:$id');
  @override
  Future<void> retry(String id) async => calls.add('retry:$id');
  @override
  Future<void> remove(String id, {bool deleteFile = false}) async =>
      calls.add('remove:$id:$deleteFile');
  @override
  Future<void> setPriority(String id, int priority) async {}
  @override
  Future<void> setMaxConcurrent(int n) async {}
  @override
  Future<void> setSpeedLimit(int bps) async {}
}

class FakeResolver implements ResolverBackend {
  CandidateView Function(String url) onInspect = (url) => direct(url);
  Object? failWith;
  final inspected = <String>[];
  @override
  Future<CandidateView> inspect(String url) async {
    inspected.add(url);
    if (failWith != null) throw failWith!;
    return onInspect(url);
  }
}

CandidateView direct(String url) => CandidateView(
      sourceId: 'generic_http',
      sourceUrl: url,
      title: 'a.mp3',
      kind: MediaKind.audio,
      formats: [FormatView(id: 'original', label: 'Original file', url: url, sizeBytes: BigInt.from(4096), supportsResume: true)],
      download: DownloadSupport.direct,
      playback: PlaybackSupport.localFile,
      fileName: 'a.mp3',
    );

class FakeBrowserStore implements BrowserStore {
  final marks = <String, String>{};
  final visits = <String>[];
  @override
  Future<void> recordVisit(String url, String title) async => visits.add(url);
  @override
  Future<List<HistoryItem>> history({int limit = 200}) async => [];
  @override
  Future<void> deleteHistoryItem(int id) async {}
  @override
  Future<void> clearHistory() async {}
  @override
  Future<void> addBookmark(String url, String title) async => marks[url] = title;
  @override
  Future<void> removeBookmark(String url) async => marks.remove(url);
  @override
  Future<bool> isBookmarked(String url) async => marks.containsKey(url);
  @override
  Future<List<BookmarkItem>> bookmarks() async => [
        for (final e in marks.entries) BookmarkItem(id: 1, url: e.key, title: e.value, createdAtMs: 1),
      ];
}

class FakeActions extends PlatformActions {
  final opened = <String>[];
  @override
  Future<bool> openFile(String path) async {
    opened.add(path);
    return true;
  }

  @override
  Future<bool> revealInFolder(String path) async => true;
}

final resolver = FakeResolver();
final libBackend = FakeLibraryBackend();
final fakeEngine = FakeEngine();

Future<(AppServices, FakeBackend)> setup(WidgetTester t) async {
  final backend = FakeBackend();
  final settings = AppSettings(MemorySettingsBackend(), defaultDownloadDir: '/dl');
  await settings.load();
  final services = AppServices(
    downloads: DownloadsController(backend)..start(),
    settings: settings,
    intake: UrlIntake(),
    actions: FakeActions(),
    resolver: resolver,
    browserStore: FakeBrowserStore(),
    library: LibraryService(libBackend),
    player: PlayerController(fakeEngine, LibraryService(libBackend)),
    studio: FakeStudio(),
  );
  await t.binding.setSurfaceSize(const Size(1000, 800));
  addTearDown(() => t.binding.setSurfaceSize(null));
  await t.pumpWidget(PmhApp(services: services));
  return (services, backend);
}

void main() {
  group('tab filtering', () {
    test('states map to the right tabs', () {
      expect(belongsToTab(view('a', DownloadState.downloading), DownloadTab.active), isTrue);
      expect(belongsToTab(view('a', DownloadState.retrying), DownloadTab.active), isTrue);
      expect(belongsToTab(view('a', DownloadState.paused), DownloadTab.queue), isTrue);
      expect(belongsToTab(view('a', DownloadState.queued), DownloadTab.queue), isTrue);
      expect(belongsToTab(view('a', DownloadState.completed), DownloadTab.completed), isTrue);
      expect(belongsToTab(view('a', DownloadState.failed), DownloadTab.failed), isTrue);
      expect(belongsToTab(view('a', DownloadState.cancelled), DownloadTab.failed), isTrue);
      expect(belongsToTab(view('a', DownloadState.failed), DownloadTab.history), isTrue);
      expect(belongsToTab(view('a', DownloadState.downloading), DownloadTab.history), isFalse);
    });
  });

  group('url intake', () {
    test('extracts urls from shared text and pmh scheme', () {
      final i = UrlIntake();
      final got = <String>[];
      i.events.listen((e) => got.add(e.url));
      expect(i.submit('Check this out: https://a.test/x.mp3, thanks', IntakeSource.shareIntent), isTrue);
      expect(i.submit('pmh://add?url=https%3A%2F%2Fb.test%2Fy.mp4', IntakeSource.uriScheme), isTrue);
      expect(i.submit('no link here', IntakeSource.manual), isFalse);
      expect(i.submit('javascript:alert(1)', IntakeSource.manual), isFalse);
      return Future<void>.delayed(Duration.zero).then((_) {
        expect(got, ['https://a.test/x.mp3', 'https://b.test/y.mp4']);
      });
    });

    test('events before a listener exists are kept', () {
      final i = UrlIntake();
      i.submit('https://a.test/1', IntakeSource.commandLine);
      expect(i.takePending().single.url, 'https://a.test/1');
      expect(i.takePending(), isEmpty);
    });
  });

  testWidgets('downloads page shows real states and wires actions', (t) async {
    final (s, backend) = await setup(t);
    await t.tap(find.text('Downloads').first);
    await t.pumpAndSettle();
    expect(find.text('Nothing is downloading right now.'), findsOneWidget);

    backend.controller.add([
      view('song', DownloadState.downloading, done: 500),
      view('movie', DownloadState.paused, done: 100),
      view('done', DownloadState.completed, done: 1000),
      view('bad', DownloadState.failed, error: 'Server said no', kind: 'access_denied'),
    ]);
    await t.pump();
    await t.pump();

    expect(find.text('song.mp3'), findsOneWidget);
    expect(find.textContaining('Downloading'), findsWidgets);
    expect(find.text('Active (1)'), findsOneWidget);
    expect(find.text('Queue (1)'), findsOneWidget);

    await t.tap(find.byTooltip('Pause').first);
    await t.pump();
    expect(backend.calls, contains('pause:song'));

    await t.tap(find.text('Queue (1)'));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Resume').first);
    await t.pump();
    expect(backend.calls, contains('resume:movie'));

    await t.tap(find.text('Failed (1)'));
    await t.pumpAndSettle();
    expect(find.textContaining('Access denied: Server said no'), findsOneWidget);
    await t.tap(find.byTooltip('Retry'));
    await t.pump();
    expect(backend.calls, contains('retry:bad'));

    await t.tap(find.text('Completed (1)'));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Open file'));
    await t.pump();
    expect((s.actions as FakeActions).opened, ['/dl/done.mp3']);
  });

  testWidgets('add dialog validates, inspects, then downloads the real format url', (t) async {
    resolver.inspected.clear();
    resolver.failWith = null;
    resolver.onInspect = (url) => direct(url);
    final (_, backend) = await setup(t);
    await t.tap(find.text('Downloads').first);
    await t.pumpAndSettle();
    await t.tap(find.text('Add download'));
    await t.pumpAndSettle();

    // Download is disabled until the link has been checked.
    expect(t.widget<FilledButton>(find.widgetWithText(FilledButton, 'Download')).onPressed, isNull);

    await t.enterText(find.byType(TextField), 'not a link');
    await t.tap(find.byTooltip('Check link'));
    await t.pump();
    expect(find.textContaining('http://'), findsWidgets);
    expect(resolver.inspected, isEmpty);

    await t.enterText(find.byType(TextField), 'https://example.com/a.mp3');
    await t.tap(find.byTooltip('Check link'));
    await t.pumpAndSettle();
    expect(find.text('a.mp3'), findsOneWidget);
    expect(find.textContaining('Can resume if interrupted'), findsOneWidget);

    await t.tap(find.widgetWithText(FilledButton, 'Download'));
    await t.pumpAndSettle();
    expect(backend.calls, ['add:https://example.com/a.mp3']);
  });

  testWidgets('unsupported sources explain why and cannot be downloaded', (t) async {
    resolver.failWith = null;
    resolver.onInspect = (url) => CandidateView(
          sourceId: 'youtube',
          sourceUrl: url,
          title: 'Some video',
          kind: MediaKind.page,
          formats: const [],
          download: DownloadSupport.unsupported,
          playback: PlaybackSupport.embeddedOfficial,
          restrictionReason: 'YouTube does not permit downloads outside its own apps.',
        );
    final (_, backend) = await setup(t);
    await t.tap(find.text('Downloads').first);
    await t.pumpAndSettle();
    await t.tap(find.text('Add download'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField), 'https://www.youtube.com/watch?v=abc');
    await t.tap(find.byTooltip('Check link'));
    await t.pumpAndSettle();
    expect(find.textContaining('does not permit downloads'), findsOneWidget);
    expect(t.widget<FilledButton>(find.widgetWithText(FilledButton, 'Download')).onPressed, isNull);
    expect(backend.calls, isEmpty);
  });

  testWidgets('inspection errors are shown and allow trying anyway', (t) async {
    resolver.failWith = Exception('Access denied by the server (HTTP 403)');
    final (_, backend) = await setup(t);
    await t.tap(find.text('Downloads').first);
    await t.pumpAndSettle();
    await t.tap(find.text('Add download'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField), 'https://example.com/x.bin');
    await t.tap(find.byTooltip('Check link'));
    await t.pumpAndSettle();
    expect(find.textContaining('Access denied'), findsOneWidget);
    await t.tap(find.text('Try downloading anyway'));
    await t.pumpAndSettle();
    expect(backend.calls, ['add:https://example.com/x.bin']);
    resolver.failWith = null;
  });
  testWidgets('intake from outside opens the add dialog prefilled', (t) async {
    final (s, _) = await setup(t);
    s.intake.submit('https://share.test/video.mp4', IntakeSource.shareIntent);
    await t.pumpAndSettle();
    expect(find.text('Add download'), findsWidgets);
    expect(find.widgetWithText(TextField, 'https://share.test/video.mp4'), findsOneWidget);
    expect(resolver.inspected, contains('https://share.test/video.mp4'), reason: 'shared links are inspected immediately');
  });

  testWidgets('library lists, searches, favorites and plays media', (t) async {
    libBackend.items
      ..clear()
      ..addAll([
        fakeItem(1, title: 'Sunrise', artist: 'Aria', durationMs: 180000),
        fakeItem(2, title: 'Moonlight', artist: 'Bo'),
      ]);
    fakeEngine.opened.clear();
    final (s, _) = await setup(t);
    await t.tap(find.text('Library').first);
    await t.pumpAndSettle();
    expect(find.text('Sunrise'), findsOneWidget);
    expect(find.text('Moonlight'), findsOneWidget);

    await t.enterText(find.byType(TextField).first, 'moon');
    await t.pumpAndSettle();
    expect(find.text('Sunrise'), findsNothing);
    expect(find.text('Moonlight'), findsOneWidget);

    await t.tap(find.byTooltip('Add to favorites'));
    await t.pumpAndSettle();
    expect(libBackend.favorites[2], isTrue);

    await t.tap(find.text('Moonlight'));
    await t.pumpAndSettle();
    expect(fakeEngine.opened, ['/m/2.mp3']);
    expect(s.player.current!.id, 2);
    expect(find.byTooltip('Pause'), findsWidgets, reason: 'mini player is visible while playing');

    await t.tap(find.text('Playlists'));
    await t.pumpAndSettle();
    expect(find.textContaining('No playlists yet'), findsOneWidget);
  });
}
