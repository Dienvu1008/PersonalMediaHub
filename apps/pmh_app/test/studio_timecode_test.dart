import 'package:flutter_test/flutter_test.dart';
import 'package:pmh_app/features/studio/studio_backend.dart';

void main() {
  test('parses common timecodes', () {
    expect(parseTimecode('0'), 0);
    expect(parseTimecode('45'), 45000);
    expect(parseTimecode('1:23'), 83000);
    expect(parseTimecode('1:02:03.5'), 3723500);
    expect(parseTimecode(' 2:05.25 '), 125250);
  });

  test('rejects invalid timecodes', () {
    for (final s in ['', 'abc', '1:60', '-5', '1:2:3:4', '1.5:00', '1::2']) {
      expect(parseTimecode(s), isNull, reason: s);
    }
  });
}
