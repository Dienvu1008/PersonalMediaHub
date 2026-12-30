import 'dart:async';

import 'package:flutter/material.dart';

import '../core/url_intake.dart';
import '../features/browser/browser_page.dart';
import '../features/downloader/add_download_dialog.dart';
import '../features/downloader/downloads_page.dart';
import '../features/home/home_page.dart';
import '../features/library/library_page.dart';
import '../features/library/media_widgets.dart';
import '../features/settings/settings_page.dart';
import '../features/studio/studio_page.dart';
import 'services.dart';

class PmhApp extends StatelessWidget {
  const PmhApp({super.key, required this.services});
  final AppServices services;

  static final navigatorKey = GlobalKey<NavigatorState>();

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: services.settings,
      builder: (context, _) => ServicesScope(
        services: services,
        child: MaterialApp(
          title: 'Personal Media Hub',
          navigatorKey: navigatorKey,
          debugShowCheckedModeBanner: false,
          themeMode: services.settings.themeMode,
          theme: _theme(Brightness.light),
          darkTheme: _theme(Brightness.dark),
          home: const AppShell(),
        ),
      ),
    );
  }

  ThemeData _theme(Brightness b) => ThemeData(
        useMaterial3: true,
        colorSchemeSeed: const Color(0xFF3F51B5),
        brightness: b,
        visualDensity: VisualDensity.adaptivePlatformDensity,
      );
}

class AppShell extends StatefulWidget {
  const AppShell({super.key});

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> {
  int _index = 0;
  StreamSubscription<IntakeEvent>? _sub;
  bool _wired = false;

  static const _destinations = [
    (Icons.home_outlined, Icons.home, 'Home'),
    (Icons.public_outlined, Icons.public, 'Browser'),
    (Icons.download_outlined, Icons.download, 'Downloads'),
    (Icons.library_music_outlined, Icons.library_music, 'Library'),
    (Icons.movie_filter_outlined, Icons.movie_filter, 'Studio'),
    (Icons.settings_outlined, Icons.settings, 'Settings'),
  ];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_wired) return;
    _wired = true;
    final s = ServicesScope.of(context);
    // Any URL arriving via any route opens the same dialog.
    _sub = s.intake.events.listen(_onIntake);
    final pending = s.intake.takePending();
    if (pending.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _onIntake(pending.last));
    }
  }

  void _onIntake(IntakeEvent e) {
    if (!mounted) return;
    showAddDownloadDialog(context, initialUrl: e.url);
  }

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  final _visited = <int>{0};

  Widget _page(int i) {
    switch (i) {
      case 0:
        return HomePage(onOpenDownloads: () => _select(2));
      case 1:
        return const BrowserPage();
      case 2:
        return const DownloadsPage();
      case 3:
        return const LibraryPage();
      case 4:
        return const StudioPage();
      default:
        return const SettingsPage();
    }
  }

  void _select(int i) => setState(() {
        _index = i;
        _visited.add(i);
      });

  /// Pages are created on first visit and then kept alive (the browser keeps its tabs).
  Widget _body() => IndexedStack(
        index: _index,
        children: [
          for (var i = 0; i < _destinations.length; i++) _visited.contains(i) ? _page(i) : const SizedBox.shrink(),
        ],
      );
  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width >= 720;
    final body = _body();
    if (wide) {
      return Scaffold(
        body: Row(
          children: [
            NavigationRail(
              selectedIndex: _index,
              labelType: NavigationRailLabelType.all,
              onDestinationSelected: _select,
              destinations: [
                for (final d in _destinations)
                  NavigationRailDestination(
                    icon: Icon(d.$1),
                    selectedIcon: Icon(d.$2),
                    label: Text(d.$3),
                  ),
              ],
            ),
            const VerticalDivider(width: 1),
            Expanded(child: Column(children: [Expanded(child: body), const MiniPlayer()])),
          ],
        ),
      );
    }
    return Scaffold(
      body: Column(children: [Expanded(child: body), const MiniPlayer()]),
      bottomNavigationBar: NavigationBar(
        selectedIndex: _index,
        onDestinationSelected: _select,
        destinations: [
          for (final d in _destinations)
            NavigationDestination(icon: Icon(d.$1), selectedIcon: Icon(d.$2), label: d.$3),
        ],
      ),
    );
  }
}
