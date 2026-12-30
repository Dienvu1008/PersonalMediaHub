import '../../src/rust/api/studio.dart' as rust;
import '../../src/rust/api/studio.dart' show StudioAudioFormat, StudioInfo, StudioSegment, StudioStatus;

export '../../src/rust/api/studio.dart' show StudioAudioFormat, StudioInfo, StudioSegment, StudioStatus;

/// Boundary to the Rust/FFmpeg media processor (fakeable in tests).
abstract class StudioBackend {
  Future<StudioStatus> status(String? ffmpegDir);
  Future<StudioInfo> inspect(String? ffmpegDir, String input);
  Future<String> extractAudio(String? ffmpegDir, String input, StudioAudioFormat format, int bitrateKbps);
  Future<List<String>> cut(String? ffmpegDir, String input, List<StudioSegment> segments, {required bool precise, int fadeMs = 0});
  Future<String> concatenate(String? ffmpegDir, List<String> inputs, String outputDir, String name, StudioAudioFormat format, int bitrateKbps);
  Future<List<String>> batchConvert(String? ffmpegDir, List<String> inputs, StudioAudioFormat format, int bitrateKbps);
  Future<String> writeMetadata(String? ffmpegDir, String input, {String? title, String? artist, String? album});
  Future<String> thumbnail(String? ffmpegDir, String input, int atMs);
}

class RustStudioBackend implements StudioBackend {
  @override
  Future<StudioStatus> status(String? ffmpegDir) => rust.studioStatus(ffmpegDir: ffmpegDir);
  @override
  Future<StudioInfo> inspect(String? ffmpegDir, String input) => rust.studioInspect(ffmpegDir: ffmpegDir, input: input);
  @override
  Future<String> extractAudio(String? ffmpegDir, String input, StudioAudioFormat format, int bitrateKbps) =>
      rust.studioExtractAudio(ffmpegDir: ffmpegDir, input: input, format: format, bitrateKbps: bitrateKbps);
  @override
  Future<List<String>> cut(String? ffmpegDir, String input, List<StudioSegment> segments, {required bool precise, int fadeMs = 0}) =>
      rust.studioCut(ffmpegDir: ffmpegDir, input: input, segments: segments, precise: precise, fadeMs: BigInt.from(fadeMs));
  @override
  Future<String> concatenate(String? ffmpegDir, List<String> inputs, String outputDir, String name, StudioAudioFormat format, int bitrateKbps) =>
      rust.studioConcatenate(ffmpegDir: ffmpegDir, inputs: inputs, outputDir: outputDir, name: name, format: format, bitrateKbps: bitrateKbps);
  @override
  Future<List<String>> batchConvert(String? ffmpegDir, List<String> inputs, StudioAudioFormat format, int bitrateKbps) =>
      rust.studioBatchConvert(ffmpegDir: ffmpegDir, inputs: inputs, format: format, bitrateKbps: bitrateKbps);
  @override
  Future<String> writeMetadata(String? ffmpegDir, String input, {String? title, String? artist, String? album}) =>
      rust.studioWriteMetadata(ffmpegDir: ffmpegDir, input: input, title: title, artist: artist, album: album);
  @override
  Future<String> thumbnail(String? ffmpegDir, String input, int atMs) =>
      rust.studioThumbnail(ffmpegDir: ffmpegDir, input: input, atMs: BigInt.from(atMs));
}

/// Parses `m:ss`, `h:mm:ss`, `ss` or `ss.mmm` into milliseconds. Returns null when invalid.
int? parseTimecode(String text) {
  final t = text.trim();
  if (t.isEmpty) return null;
  final parts = t.split(':');
  if (parts.length > 3) return null;
  double total = 0;
  for (var i = 0; i < parts.length; i++) {
    final v = double.tryParse(parts[i]);
    if (v == null || v < 0) return null;
    final isLast = i == parts.length - 1;
    if (!isLast && v != v.truncateToDouble()) return null;
    if (i > 0 && v >= 60) return null;
    total = total * 60 + v;
  }
  return (total * 1000).round();
}
