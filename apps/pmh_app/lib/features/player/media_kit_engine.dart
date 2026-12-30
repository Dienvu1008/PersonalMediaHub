import 'dart:async';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:media_kit/media_kit.dart';
import 'package:media_kit_video/media_kit_video.dart';
import 'package:path/path.dart' as p;

import 'player_controller.dart';

/// Production [PlayerEngine] backed by libmpv (media_kit): audio and video, local files only.
class MediaKitEngine extends PlayerEngine {
  MediaKitEngine() : player = Player(), _errors = StreamController<String>.broadcast() {
    _errSub = player.stream.error.listen(_errors.add);
  }

  final Player player;
  final StreamController<String> _errors;
  StreamSubscription<String>? _errSub;

  /// Created on the first video only. An attached video output whose surface is never shown
  /// blocks libmpv commands (verified on Windows: `open` never completes for audio files).
  VideoController? _video;

  static const _videoExts = ['.mp4', '.m4v', '.mkv', '.webm', '.mov', '.avi', '.ts'];
  static const _subtitleExts = ['.srt', '.vtt', '.ass', '.ssa'];

  @override
  Stream<Duration> get position => player.stream.position;
  @override
  Stream<Duration> get duration => player.stream.duration;
  @override
  Stream<bool> get playing => player.stream.playing;
  @override
  Stream<bool> get completed => player.stream.completed;
  @override
  Stream<String> get errors => _errors.stream;

  @override
  Future<void> open(String path, {Duration start = Duration.zero, bool play = true}) async {
    if (_video == null && _videoExts.contains(p.extension(path).toLowerCase())) {
      _video = VideoController(player);
    }
    await player.open(Media(path, start: start), play: play);
    await _attachSidecarSubtitles(path);
  }

  /// Uses a subtitle file with the same name next to the video, if one exists.
  Future<void> _attachSidecarSubtitles(String path) async {
    final base = p.withoutExtension(path);
    for (final ext in _subtitleExts) {
      final f = File('$base$ext');
      if (await f.exists()) {
        await player.setSubtitleTrack(SubtitleTrack.uri(f.uri.toString(), title: 'Sidecar', language: 'und'));
        return;
      }
    }
  }

  @override
  Future<void> play() => player.play();
  @override
  Future<void> pause() => player.pause();
  @override
  Future<void> seek(Duration to) => player.seek(to);
  @override
  Future<void> setVolume(double v) => player.setVolume(v * 100);
  @override
  Future<void> setRate(double r) => player.setRate(r);
  @override
  Future<void> stop() => player.stop();

  @override
  Widget? buildVideoSurface(BuildContext context) {
    final v = _video;
    return v == null ? null : Video(controller: v, controls: AdaptiveVideoControls);
  }

  @override
  Future<void> dispose() async {
    await _errSub?.cancel();
    await _errors.close();
    await player.dispose();
  }
}
