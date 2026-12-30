import 'dart:io';

import 'package:url_launcher/url_launcher.dart';

/// OS-specific "open file / reveal in folder" actions behind one interface.
abstract class PlatformActions {
  Future<bool> openFile(String path);
  Future<bool> revealInFolder(String path);

  /// Whether the platform can copy finished files into shared media storage.
  bool get supportsExport => false;
  Future<bool> exportToShared(String path, {String? name}) async => false;

  /// Message shown when [revealInFolder] is not possible.
  String get revealUnavailableMessage => 'The folder could not be opened.';
}

class DesktopPlatformActions extends PlatformActions {
  @override
  Future<bool> openFile(String path) async {
    if (!await File(path).exists()) return false;
    return launchUrl(Uri.file(path));
  }

  @override
  Future<bool> revealInFolder(String path) async {
    if (Platform.isWindows) {
      // explorer returns exit code 1 even on success.
      await Process.run('explorer.exe', ['/select,', path]);
      return true;
    }
    return launchUrl(Uri.file(File(path).parent.path));
  }
}
