// The 0.5.x-compatible tray/window APIs are used deliberately: the native replacement in
// tray_manager/window_manager 0.6+ is new. Revisit when the legacy API is removed.
// ignore_for_file: deprecated_member_use
import 'dart:async';
import 'dart:io';

import 'package:app_links/app_links.dart';
import 'package:local_notifier/local_notifier.dart';
import 'package:tray_manager/legacy.dart';
import 'package:window_manager/legacy.dart';

import '../core/url_intake.dart';
import '../features/downloader/download_backend.dart';
import '../features/downloader/downloads_controller.dart';
import '../src/rust/api/downloader.dart' as rust;

/// Windows integration: `pmh://` links, single instance, system tray,
/// close-to-tray and completion notifications.
class WindowsHost with TrayListener, WindowListener {
  WindowsHost(this._downloads);

  final DownloadsController _downloads;
  bool _quitting = false;
  StreamSubscription<void>? _finishedSub;

  static const _scheme = 'pmh';

  /// Registers `pmh://` for the current user so browsers can hand links to PMH.
  /// Per-user registry keys need no administrator rights and are idempotent.
  static Future<void> registerUriScheme() async {
    final exe = Platform.resolvedExecutable;
    const root = r'HKCU\Software\Classes\' + _scheme;
    Future<void> reg(List<String> a) => Process.run('reg', ['add', ...a, '/f']);
    await reg([root, '/ve', '/d', 'URL:Personal Media Hub']);
    await reg([root, '/v', 'URL Protocol', '/d', '']);
    await reg(['$root\\shell\\open\\command', '/ve', '/d', '"$exe" "%1"']);
  }

  Future<void> init(UrlIntake intake) async {
    await registerUriScheme().catchError((_) {});

    // Links forwarded by a second instance (`pmh://add?url=...`).
    AppLinks().uriLinkStream.listen((uri) => intake.submit(uri.toString(), IntakeSource.uriScheme));

    await windowManager.ensureInitialized();
    await windowManager.setPreventClose(true);
    await windowManager.setTitle('Personal Media Hub');
    windowManager.addListener(this);

    await trayManager.setIcon('assets/tray_icon.ico');
    await trayManager.setToolTip('Personal Media Hub');
    await trayManager.setContextMenu(Menu(items: [
      MenuItem(key: 'show', label: 'Open Personal Media Hub'),
      MenuItem.separator(),
      MenuItem(key: 'pause_all', label: 'Pause all downloads'),
      MenuItem(key: 'resume_all', label: 'Resume all downloads'),
      MenuItem.separator(),
      MenuItem(key: 'quit', label: 'Quit'),
    ]));
    trayManager.addListener(this);

    await localNotifier.setup(
      appName: 'Personal Media Hub',
      shortcutPolicy: ShortcutPolicy.requireCreate,
    );
    _finishedSub = _downloads.finished.listen(_notify);
  }

  void _notify(DownloadView d) {
    final failed = d.state == DownloadState.failed;
    LocalNotification(
      title: failed ? 'Download failed' : 'Download complete',
      body: failed ? '${d.fileName}: ${d.errorMessage ?? 'unknown error'}' : d.fileName,
    )
      ..onClick = _show
      ..show();
  }

  Future<void> _show() async {
    await windowManager.show();
    await windowManager.focus();
  }

  Future<void> _quit() async {
    _quitting = true;
    await rust.shutdownEngine();
    await trayManager.destroy();
    await windowManager.setPreventClose(false);
    await windowManager.destroy();
  }

  /// Closing the window keeps downloads running in the tray.
  @override
  void onWindowClose() async {
    if (_quitting) return;
    await windowManager.hide();
  }

  @override
  void onTrayIconMouseDown() => _show();

  @override
  void onTrayIconRightMouseDown() => trayManager.popUpContextMenu();

  @override
  void onTrayMenuItemClick(MenuItem menuItem) {
    switch (menuItem.key) {
      case 'show':
        _show();
      case 'pause_all':
        _downloads.pauseAll();
      case 'resume_all':
        _downloads.resumeAll();
      case 'quit':
        _quit();
    }
  }

  void dispose() {
    _finishedSub?.cancel();
    trayManager.removeListener(this);
    windowManager.removeListener(this);
  }
}
