import 'package:flutter_test/flutter_test.dart';
import 'package:pmh_app/features/browser/browser_logic.dart';

void main() {
  group('normalizeAddress', () {
    test('keeps http(s) urls', () {
      expect(normalizeAddress('https://a.test/x?y=1'), 'https://a.test/x?y=1');
      expect(normalizeAddress('  http://a.test '), 'http://a.test');
    });
    test('adds https to host-like input', () {
      expect(normalizeAddress('example.com/music'), 'https://example.com/music');
      expect(normalizeAddress('localhost:8080/x'), 'https://localhost:8080/x');
    });
    test('turns words into a search', () {
      expect(normalizeAddress('lofi beats'), 'https://duckduckgo.com/?q=lofi+beats');
      expect(normalizeAddress('hello'), 'https://duckduckgo.com/?q=hello');
    });
    test('never loads dangerous schemes directly', () {
      for (final s in ['javascript:alert(1)', 'file:///c:/windows/win.ini', 'data:text/html,hi', 'intent://x#Intent;end']) {
        expect(normalizeAddress(s), startsWith('https://duckduckgo.com/?q='), reason: s);
      }
    });
    test('empty input yields empty', () => expect(normalizeAddress('   '), ''));
  });

  group('parseMediaHits', () {
    test('parses, dedupes and filters non-http urls', () {
      final hits = parseMediaHits('[{"url":"https://a.test/1.mp3","kind":"audio","label":"One"},'
          '{"url":"https://a.test/1.mp3","kind":"link","label":"dup"},'
          '{"url":"blob:https://a.test/xyz","kind":"video","label":"blob"},'
          '{"url":"javascript:1","kind":"link","label":""},'
          '{"url":"https://a.test/2.mp4","kind":"video"}]');
      expect(hits.map((h) => h.url), ['https://a.test/1.mp3', 'https://a.test/2.mp4']);
      expect(hits.first.label, 'One');
    });
    test('tolerates garbage', () {
      expect(parseMediaHits(null), isEmpty);
      expect(parseMediaHits('not json'), isEmpty);
      expect(parseMediaHits('{"a":1}'), isEmpty);
      expect(parseMediaHits('[1,2,"x"]'), isEmpty);
    });
  });
}
