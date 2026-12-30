import 'dart:convert';

/// Turns text typed in the address bar into a URL to load.
/// Plain words become a web search; host-like text gets `https://`.
String normalizeAddress(String input) {
  final t = input.trim();
  if (t.isEmpty) return '';
  final lower = t.toLowerCase();
  if (lower.startsWith('http://') || lower.startsWith('https://')) return t;
  // Block other schemes (javascript:, file:, data:, …) from the address bar.
  if (RegExp(r'^[a-z][a-z0-9+.-]*:(?!\d+(/|$))', caseSensitive: false).hasMatch(t) && !t.contains(' ')) {
    return 'https://duckduckgo.com/?q=${Uri.encodeQueryComponent(t)}';
  }
  final looksLikeHost = !t.contains(' ') && (t.contains('.') || t.startsWith('localhost')) && !t.endsWith('.');
  if (looksLikeHost) return 'https://$t';
  return 'https://duckduckgo.com/?q=${Uri.encodeQueryComponent(t)}';
}

class MediaHit {
  const MediaHit({required this.url, required this.kind, required this.label});
  final String url;

  /// `video`, `audio`, `link` or `meta`.
  final String kind;
  final String label;
}

/// Script that lists media-looking resources in the current page. It only reads the DOM and
/// returns a JSON string; nothing found here is treated as downloadable until the resolver
/// has inspected it.
const mediaScanScript = r'''
(function () {
  var out = new Map();
  function add(u, kind, label) {
    try {
      if (!u) return;
      var a = new URL(u, document.baseURI);
      if (a.protocol !== 'http:' && a.protocol !== 'https:') return;
      out.set(a.href, { url: a.href, kind: kind, label: String(label || '').trim().slice(0, 120) });
    } catch (e) {}
  }
  document.querySelectorAll('video,audio').forEach(function (el) {
    var k = el.tagName.toLowerCase();
    add(el.currentSrc || el.src, k, el.title || document.title);
    el.querySelectorAll('source').forEach(function (s) { add(s.src, k, document.title); });
  });
  var ext = /\.(mp3|m4a|aac|flac|wav|ogg|opus|mp4|m4v|webm|mkv|mov|avi|jpg|jpeg|png|gif|webp|zip|7z|rar|pdf)([?#]|$)/i;
  document.querySelectorAll('a[href]').forEach(function (a) {
    if (a.hasAttribute('download') || ext.test(a.href)) add(a.href, 'link', a.download || a.textContent || a.title);
  });
  document.querySelectorAll('meta[property="og:video"],meta[property="og:audio"]').forEach(function (m) {
    add(m.content, 'meta', document.title);
  });
  return JSON.stringify(Array.from(out.values()).slice(0, 100));
})()
''';

List<MediaHit> parseMediaHits(Object? raw) {
  if (raw == null) return const [];
  try {
    final decoded = raw is String ? jsonDecode(raw) : raw;
    if (decoded is! List) return const [];
    final seen = <String>{};
    final hits = <MediaHit>[];
    for (final e in decoded) {
      if (e is! Map) continue;
      final url = e['url'];
      if (url is! String || !(url.startsWith('http://') || url.startsWith('https://'))) continue;
      if (!seen.add(url)) continue;
      hits.add(MediaHit(
        url: url,
        kind: (e['kind'] as String?) ?? 'link',
        label: (e['label'] as String?) ?? '',
      ));
    }
    return hits;
  } catch (_) {
    return const [];
  }
}
