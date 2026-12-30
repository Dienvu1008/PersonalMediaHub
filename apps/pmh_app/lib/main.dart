import 'dart:io';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import 'app/app.dart';
import 'app/services.dart';
import 'core/platform_actions.dart';
import 'platform/android_host.dart';
import 'platform/windows_host.dart';
import 'core/settings_store.dart';
import 'core/url_intake.dart';
import 'features/downloader/download_backend.dart';
import 'features/browser/browser_store.dart';
import 'features/downloader/downloads_controller.dart';
import 'features/downloader/resolver_backend.dart';
import 'features/library/library_service.dart';
import 'features/player/media_kit_engine.dart';
import 'features/player/player_controller.dart';
import 'features/studio/studio_backend.dart';
import 'package:media_kit/media_kit.dart';
import 'src/rust/api/downloader.dart' as rust;
import 'src/rust/frb_generated.dart';

Future<String> _defaultDownloadDir() async {
  if (Platform.isAndroid) {
    // App-specific external storage: no permission needed, visible to file managers.
    final ext = await getExternalStorageDirectory();
    return p.join((ext ?? await getApplicationDocumentsDirectory()).path, 'Downloads');
  }
  final dl = await getDownloadsDirectory() ?? await getApplicationDocumentsDirectory();
  return p.join(dl.path, 'PersonalMediaHub');
}

Future<void> main(List<String> args) async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();
  MediaKit.ensureInitialized();

  final dataDir = await getApplicationSupportDirectory();
  final settingsBackend = RustSettingsBackend();

  final recovery = await rust.initEngine(
    config: rust.EngineConfig(
      dbPath: p.join(dataDir.path, 'pmh.db'),
      maxConcurrent: 3,
      speedLimitBps: BigInt.zero,
      allowPrivateNetwork: false,
    ),
  );

  final settings = AppSettings(settingsBackend, defaultDownloadDir: await _defaultDownloadDir());
  await settings.load();

  final backend = RustDownloadBackend();
  Future<void> apply(AppSettings s) async {
    await backend.setMaxConcurrent(s.maxConcurrent);
    await backend.setSpeedLimit(s.speedLimitKbps * 1024);
  }

  await apply(settings);

  final downloads = DownloadsController(backend)..start();
  final intake = UrlIntake();
  for (final a in args) {
    intake.submit(a, IntakeSource.commandLine);
  }

  final PlatformActions actions;
  if (Platform.isAndroid) {
    final host = AndroidHost();
    await host.attachIntake(intake);
    await host.requestNotificationPermission();
    host.bindService(downloads);
    actions = host;
  } else {
    actions = DesktopPlatformActions();
    if (Platform.isWindows) {
      await WindowsHost(downloads).init(intake);
    }
  }

  final library = LibraryService(RustLibraryBackend());
  final player = PlayerController(MediaKitEngine(), library);

  // Completed downloads are added to the library automatically.
  downloads.finished.listen((d) {
    if (d.state == DownloadState.completed && d.finalPath != null) {
      library.indexCompleted(d.finalPath!, sourceUrl: d.url);
    }
  });
  // Pick up files that were downloaded while the app was closed (cheap: unchanged files are skipped).
  library.scan(settings.downloadDir).catchError((_) => ScanSummary(indexed: 0, markedMissing: 0, errors: 0));

  final services = AppServices(
    downloads: downloads,
    settings: settings,
    intake: intake,
    actions: actions,
    resolver: RustResolverBackend(),
    browserStore: RustBrowserStore(),
    library: library,
    player: player,
    studio: RustStudioBackend(),
    applyEngineSettings: apply,
  );

  debugPrint('PMH engine ready: requeued=${recovery.requeued} '
      'completed=${recovery.completed} missing=${recovery.missingFiles}');

  // Keep partial files and mark jobs Interrupted when the app is closed.
  AppLifecycleListener(onExitRequested: () async {
    await rust.shutdownEngine();
    return AppExitResponse.exit;
  });

  runApp(PmhApp(services: services));
}
