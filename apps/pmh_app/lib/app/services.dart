import 'package:flutter/widgets.dart';

import '../core/platform_actions.dart';
import '../core/settings_store.dart';
import '../core/url_intake.dart';
import '../features/browser/browser_store.dart';
import '../features/downloader/downloads_controller.dart';
import '../features/downloader/resolver_backend.dart';
import '../features/library/library_service.dart';
import '../features/player/player_controller.dart';
import '../features/studio/studio_backend.dart';

/// Application-wide services, provided through [ServicesScope].
class AppServices {
  AppServices({
    required this.downloads,
    required this.settings,
    required this.intake,
    required this.actions,
    required this.resolver,
    required this.browserStore,
    required this.library,
    required this.player,
    required this.studio,
    this.applyEngineSettings,
  });

  final DownloadsController downloads;
  final AppSettings settings;
  final UrlIntake intake;
  final PlatformActions actions;
  final ResolverBackend resolver;
  final BrowserStore browserStore;
  final LibraryService library;
  final PlayerController player;
  final StudioBackend studio;

  /// Pushes concurrency / speed-limit settings into the engine.
  final Future<void> Function(AppSettings)? applyEngineSettings;
}

class ServicesScope extends InheritedWidget {
  const ServicesScope({super.key, required this.services, required super.child});

  final AppServices services;

  static AppServices of(BuildContext context) {
    final s = context.dependOnInheritedWidgetOfExactType<ServicesScope>();
    assert(s != null, 'ServicesScope missing');
    return s!.services;
  }

  @override
  bool updateShouldNotify(ServicesScope old) => services != old.services;
}
