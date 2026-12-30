import 'dart:async';

import 'format.dart';

enum IntakeSource { manual, clipboard, browser, uriScheme, shareIntent, commandLine }

class IntakeEvent {
  const IntakeEvent(this.url, this.source);
  final String url;
  final IntakeSource source;
}

/// Single entry point for every way a URL can reach the app
/// (typed, pasted, browser, `pmh://` scheme, Android share, command line).
class UrlIntake {
  UrlIntake();

  final _controller = StreamController<IntakeEvent>.broadcast();
  final _pending = <IntakeEvent>[];

  Stream<IntakeEvent> get events => _controller.stream;

  /// Events received before the UI started listening.
  List<IntakeEvent> takePending() {
    final r = List<IntakeEvent>.from(_pending);
    _pending.clear();
    return r;
  }

  /// Returns true when a usable http(s) URL was found.
  String? _lastUrl;
  DateTime _lastAt = DateTime.fromMillisecondsSinceEpoch(0);

  bool submit(String? raw, IntakeSource source) {
    final url = extractUrl(unwrapPmhScheme(raw));
    if (url == null) return false;
    // The same link often arrives twice (command line + forwarded link); show it once.
    final now = DateTime.now();
    if (url == _lastUrl && now.difference(_lastAt) < const Duration(seconds: 3)) return true;
    _lastUrl = url;
    _lastAt = now;
    final e = IntakeEvent(url, source);
    if (_controller.hasListener) {
      _controller.add(e);
    } else {
      _pending.add(e);
    }
    return true;
  }

  void dispose() => _controller.close();
}

/// Accepts `pmh://add?url=<encoded>` (and `pmh:<encoded-url>`), returning the inner URL.
String? unwrapPmhScheme(String? raw) {
  if (raw == null) return null;
  final t = raw.trim();
  if (!t.toLowerCase().startsWith('pmh:')) return t;
  final uri = Uri.tryParse(t);
  final q = uri?.queryParameters['url'];
  if (q != null) return q;
  final rest = t.substring(4).replaceFirst(RegExp(r'^/+'), '');
  return Uri.decodeFull(rest);
}
