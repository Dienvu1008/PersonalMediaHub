import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

import '../../app/services.dart';
import '../../core/format.dart';
import 'studio_backend.dart';

/// Media Studio: inspect, extract audio, cut, convert, join, tag, thumbnail (FFmpeg).
class StudioPage extends StatefulWidget {
  const StudioPage({super.key});

  @override
  State<StudioPage> createState() => _StudioPageState();
}

class _SegmentRow {
  _SegmentRow([String start = '', String end = ''])
      : start = TextEditingController(text: start),
        end = TextEditingController(text: end);
  final TextEditingController start;
  final TextEditingController end;
  void dispose() {
    start.dispose();
    end.dispose();
  }
}

class _StudioPageState extends State<StudioPage> {
  StudioStatus? _status;
  String? _input;
  StudioInfo? _info;
  String? _error;
  bool _busy = false;
  final _results = <String>[];

  StudioAudioFormat _format = StudioAudioFormat.mp3;
  int _bitrate = 192;
  bool _precise = true;
  int _fadeMs = 0;
  final _segments = <_SegmentRow>[_SegmentRow()];
  final _title = TextEditingController();
  final _artist = TextEditingController();
  final _album = TextEditingController();
  bool _inited = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_inited) {
      _inited = true;
      _refreshStatus();
    }
  }

  @override
  void dispose() {
    for (final s in _segments) {
      s.dispose();
    }
    _title.dispose();
    _artist.dispose();
    _album.dispose();
    super.dispose();
  }

  AppServices get _s => ServicesScope.of(context);

  Future<void> _refreshStatus() async {
    final st = await _s.studio.status(_s.settings.ffmpegDir);
    if (mounted) setState(() => _status = st);
  }

  String _clean(Object e) => e
      .toString()
      .replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '')
      .replaceFirst(RegExp(r'^AnyhowException\((.*)\)$', dotAll: true), r'$1');

  Future<void> _pickInput() async {
    final files = await FilePicker.pickFiles(dialogTitle: 'Choose a media file', type: FileType.media);
    final path = files.isEmpty ? null : files.first.path;
    if (path != null) await _load(path);
  }

  Future<void> _load(String path) async {
    setState(() {
      _input = path;
      _info = null;
      _error = null;
      _busy = true;
    });
    try {
      final info = await _s.studio.inspect(_s.settings.ffmpegDir, path);
      if (!mounted) return;
      setState(() {
        _info = info;
        final d = info.durationMs?.toInt();
        if (d != null && _segments.length == 1 && _segments.first.end.text.isEmpty) {
          _segments.first.start.text = '0:00';
          _segments.first.end.text = formatDuration(Duration(milliseconds: d));
        }
      });
    } catch (e) {
      if (mounted) setState(() => _error = _clean(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _run(Future<List<String>> Function() op) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final outs = await op();
      final ok = outs.where((o) => !o.startsWith('ERROR:')).toList();
      final failed = outs.where((o) => o.startsWith('ERROR:')).toList();
      for (final o in ok) {
        await _s.library.indexCompleted(o);
      }
      if (!mounted) return;
      setState(() {
        _results.insertAll(0, outs);
        if (failed.isNotEmpty) _error = '${failed.length} file(s) could not be processed.';
      });
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('Created ${ok.length} file(s). The originals were not changed.')));
    } catch (e) {
      if (mounted) setState(() => _error = _clean(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  List<StudioSegment>? _parseSegments() {
    final out = <StudioSegment>[];
    for (final (i, r) in _segments.indexed) {
      final a = parseTimecode(r.start.text);
      final b = parseTimecode(r.end.text);
      if (a == null || b == null) {
        setState(() => _error = 'Segment ${i + 1}: use times like 1:23 or 0:01:23.5');
        return null;
      }
      if (b <= a) {
        setState(() => _error = 'Segment ${i + 1}: the end must be after the start.');
        return null;
      }
      out.add(StudioSegment(startMs: BigInt.from(a), endMs: BigInt.from(b)));
    }
    return out;
  }

  @override
  Widget build(BuildContext context) {
    final st = _status;
    return Scaffold(
      appBar: AppBar(title: const Text('Media Studio')),
      body: st == null
          ? const Center(child: CircularProgressIndicator())
          : !st.available
              ? _Unavailable(detail: st.detail, onRetry: _refreshStatus)
              : ListView(
                  padding: const EdgeInsets.all(16),
                  children: [
                    Text(st.detail, style: Theme.of(context).textTheme.bodySmall),
                    const SizedBox(height: 8),
                    _inputCard(),
                    if (_busy) const Padding(padding: EdgeInsets.symmetric(vertical: 8), child: LinearProgressIndicator()),
                    if (_error != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 8),
                        child: Text(_error!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
                      ),
                    if (_info != null) ...[
                      _formatCard(),
                      if (_info!.hasAudio && _info!.hasVideo) _extractCard(),
                      _cutCard(),
                      if (_info!.hasAudio) _convertCard(),
                      _tagsCard(),
                      if (_info!.hasVideo) _thumbCard(),
                    ],
                    _batchCard(),
                    if (_results.isNotEmpty) _resultsCard(),
                  ],
                ),
    );
  }

  Widget _card(String title, String subtitle, List<Widget> children) => Card(
        margin: const EdgeInsets.only(top: 12),
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(title, style: Theme.of(context).textTheme.titleMedium),
            const SizedBox(height: 2),
            Text(subtitle, style: Theme.of(context).textTheme.bodySmall),
            const SizedBox(height: 12),
            ...children,
          ]),
        ),
      );

  Widget _inputCard() {
    final info = _info;
    return _card(
      'File',
      'Pick an audio or video file stored on this device. The original file is never modified.',
      [
        Row(children: [
          Expanded(child: Text(_input == null ? 'No file chosen' : p.basename(_input!), overflow: TextOverflow.ellipsis)),
          FilledButton.tonalIcon(onPressed: _busy ? null : _pickInput, icon: const Icon(Icons.folder_open), label: const Text('Choose file')),
        ]),
        if (info != null) ...[
          const SizedBox(height: 8),
          Text([
            if (info.durationMs != null) formatDuration(Duration(milliseconds: info.durationMs!.toInt())),
            info.format,
            for (final s in info.streams)
              s.kind == 'video'
                  ? 'video ${s.codec} ${s.width}×${s.height}'
                  : s.kind == 'audio'
                      ? 'audio ${s.codec}${s.sampleRate != null ? ' ${s.sampleRate} Hz' : ''}${s.channels != null ? ' ${s.channels}ch' : ''}'
                      : '${s.kind} ${s.codec}',
          ].join('  •  ')),
        ],
      ],
    );
  }

  Widget _formatCard() => _card('Output format', 'Used by extract, convert and join.', [
        Wrap(spacing: 12, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
          DropdownButton<StudioAudioFormat>(
            value: _format,
            onChanged: (v) => setState(() => _format = v ?? _format),
            items: const [
              DropdownMenuItem(value: StudioAudioFormat.mp3, child: Text('MP3')),
              DropdownMenuItem(value: StudioAudioFormat.m4A, child: Text('M4A (AAC)')),
              DropdownMenuItem(value: StudioAudioFormat.opus, child: Text('Opus')),
              DropdownMenuItem(value: StudioAudioFormat.flac, child: Text('FLAC (lossless)')),
              DropdownMenuItem(value: StudioAudioFormat.wav, child: Text('WAV (uncompressed)')),
              DropdownMenuItem(value: StudioAudioFormat.copy, child: Text('Keep original (no re-encode)')),
            ],
          ),
          if (_format == StudioAudioFormat.mp3 || _format == StudioAudioFormat.m4A || _format == StudioAudioFormat.opus)
            DropdownButton<int>(
              value: _bitrate,
              onChanged: (v) => setState(() => _bitrate = v ?? _bitrate),
              items: [for (final b in const [96, 128, 192, 256, 320]) DropdownMenuItem(value: b, child: Text('$b kbps'))],
            ),
        ]),
      ]);

  Widget _extractCard() => _card('Extract audio', 'Save the soundtrack of this video as an audio file.', [
        FilledButton.icon(
          onPressed: _busy ? null : () => _run(() async => [await _s.studio.extractAudio(_s.settings.ffmpegDir, _input!, _format, _bitrate)]),
          icon: const Icon(Icons.audiotrack),
          label: const Text('Extract audio'),
        ),
      ]);

  Widget _cutCard() => _card(
        'Trim and split',
        'One segment creates a trimmed copy; several segments create one file each. '
            'Fast cut copies the stream without re-encoding (instant, but may be off by a fraction of a second). '
            'Precise cut re-encodes for exact times and supports fades.',
        [
          for (final (i, r) in _segments.indexed)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Row(children: [
                SizedBox(width: 28, child: Text('${i + 1}.')),
                Expanded(child: TextField(controller: r.start, decoration: const InputDecoration(labelText: 'Start', hintText: '0:30', isDense: true))),
                const SizedBox(width: 8),
                Expanded(child: TextField(controller: r.end, decoration: const InputDecoration(labelText: 'End', hintText: '1:45', isDense: true))),
                IconButton(
                  tooltip: 'Remove segment',
                  icon: const Icon(Icons.remove_circle_outline),
                  onPressed: _segments.length == 1
                      ? null
                      : () => setState(() => _segments.removeAt(i).dispose()),
                ),
              ]),
            ),
          Wrap(spacing: 12, runSpacing: 8, crossAxisAlignment: WrapCrossAlignment.center, children: [
            TextButton.icon(onPressed: () => setState(() => _segments.add(_SegmentRow())), icon: const Icon(Icons.add), label: const Text('Add segment')),
            SegmentedButton<bool>(
              segments: const [
                ButtonSegment(value: false, label: Text('Fast cut')),
                ButtonSegment(value: true, label: Text('Precise cut')),
              ],
              selected: {_precise},
              onSelectionChanged: (v) => setState(() => _precise = v.first),
            ),
            if (_precise)
              DropdownButton<int>(
                value: _fadeMs,
                onChanged: (v) => setState(() => _fadeMs = v ?? 0),
                items: const [
                  DropdownMenuItem(value: 0, child: Text('No fade')),
                  DropdownMenuItem(value: 500, child: Text('Fade 0.5 s')),
                  DropdownMenuItem(value: 1000, child: Text('Fade 1 s')),
                  DropdownMenuItem(value: 3000, child: Text('Fade 3 s')),
                ],
              ),
          ]),
          const SizedBox(height: 8),
          FilledButton.icon(
            onPressed: _busy
                ? null
                : () {
                    final segs = _parseSegments();
                    if (segs == null) return;
                    _run(() => _s.studio.cut(_s.settings.ffmpegDir, _input!, segs, precise: _precise, fadeMs: _precise ? _fadeMs : 0));
                  },
            icon: const Icon(Icons.content_cut),
            label: Text(_segments.length == 1 ? 'Export trimmed file' : 'Export ${_segments.length} files'),
          ),
        ],
      );

  Widget _convertCard() => _card('Convert', 'Save a copy in the output format above.', [
        FilledButton.icon(
          onPressed: _busy ? null : () => _run(() => _s.studio.batchConvert(_s.settings.ffmpegDir, [_input!], _format, _bitrate)),
          icon: const Icon(Icons.transform),
          label: const Text('Convert'),
        ),
      ]);

  Widget _tagsCard() => _card('Edit tags', 'Writes a tagged copy without re-encoding.', [
        TextField(controller: _title, decoration: const InputDecoration(labelText: 'Title', isDense: true)),
        TextField(controller: _artist, decoration: const InputDecoration(labelText: 'Artist', isDense: true)),
        TextField(controller: _album, decoration: const InputDecoration(labelText: 'Album', isDense: true)),
        const SizedBox(height: 8),
        FilledButton.icon(
          onPressed: _busy
              ? null
              : () {
                  String? v(TextEditingController c) => c.text.trim().isEmpty ? null : c.text.trim();
                  if (v(_title) == null && v(_artist) == null && v(_album) == null) {
                    setState(() => _error = 'Enter at least one tag.');
                    return;
                  }
                  _run(() async => [await _s.studio.writeMetadata(_s.settings.ffmpegDir, _input!, title: v(_title), artist: v(_artist), album: v(_album))]);
                },
          icon: const Icon(Icons.sell_outlined),
          label: const Text('Save tagged copy'),
        ),
      ]);

  Widget _thumbCard() => _card('Thumbnail', 'Save a still frame from 10% into the video as a JPEG.', [
        FilledButton.icon(
          onPressed: _busy
              ? null
              : () => _run(() async => [
                    await _s.studio.thumbnail(_s.settings.ffmpegDir, _input!, ((_info!.durationMs?.toInt() ?? 0) * 0.1).round()),
                  ]),
          icon: const Icon(Icons.image_outlined),
          label: const Text('Create thumbnail'),
        ),
      ]);

  Widget _batchCard() => _card(
        'Batch convert and join',
        'Work on several files at once. Results are saved next to each file (join: in the download folder).',
        [
          Wrap(spacing: 12, runSpacing: 8, children: [
            OutlinedButton.icon(
              onPressed: _busy
                  ? null
                  : () async {
                      final files = await FilePicker.pickFiles(dialogTitle: 'Files to convert', type: FileType.media);
                      final paths = [for (final f in files) if (f.path != null) f.path!];
                      if (paths.isEmpty) return;
                      await _run(() => _s.studio.batchConvert(_s.settings.ffmpegDir, paths, _format, _bitrate));
                    },
              icon: const Icon(Icons.library_add),
              label: const Text('Convert files…'),
            ),
            OutlinedButton.icon(
              onPressed: _busy
                  ? null
                  : () async {
                      final files = await FilePicker.pickFiles(dialogTitle: 'Audio files to join (in order)', type: FileType.audio);
                      final paths = [for (final f in files) if (f.path != null) f.path!];
                      if (paths.length < 2) {
                        if (mounted && files.isNotEmpty) setState(() => _error = 'Choose at least two files to join.');
                        return;
                      }
                      await _run(() async => [
                            await _s.studio.concatenate(_s.settings.ffmpegDir, paths, _s.settings.downloadDir, 'Joined ${DateTime.now().toIso8601String().split('.').first.replaceAll(':', '-')}', _format, _bitrate),
                          ]);
                    },
              icon: const Icon(Icons.merge),
              label: const Text('Join audio files…'),
            ),
          ]),
          if (_info == null) const Padding(padding: EdgeInsets.only(top: 8), child: Text('Tip: batch conversion uses the output format chosen after opening a file (MP3 192 kbps by default).')),
        ],
      );

  Widget _resultsCard() => _card('Created files', 'New files are also added to the library.', [
        for (final r in _results.take(30))
          ListTile(
            dense: true,
            contentPadding: EdgeInsets.zero,
            leading: Icon(r.startsWith('ERROR:') ? Icons.error_outline : Icons.check_circle_outline,
                color: r.startsWith('ERROR:') ? Theme.of(context).colorScheme.error : null),
            title: Text(r.startsWith('ERROR:') ? r.substring(7) : p.basename(r), maxLines: 2, overflow: TextOverflow.ellipsis),
            trailing: r.startsWith('ERROR:')
                ? null
                : IconButton(tooltip: 'Show in folder', icon: const Icon(Icons.folder_open), onPressed: () => _s.actions.revealInFolder(r)),
          ),
      ]);
}

class _Unavailable extends StatelessWidget {
  const _Unavailable({required this.detail, required this.onRetry});
  final String detail;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final android = Platform.isAndroid;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Icon(Icons.movie_filter_outlined, size: 48, color: Theme.of(context).colorScheme.outline),
          const SizedBox(height: 12),
          Text('Media Studio needs FFmpeg', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: 8),
          Text(
            android
                ? 'Media Studio is not available on Android yet: PMH does not ship an FFmpeg build for Android. '
                    'Downloads, the library and the player work normally.'
                : 'Install FFmpeg (for example: winget install Gyan.FFmpeg.Essentials), or put ffmpeg.exe and ffprobe.exe '
                    'next to the app or in a folder chosen in Settings, then press Check again.',
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 8),
          Text(detail, style: Theme.of(context).textTheme.bodySmall, textAlign: TextAlign.center),
          const SizedBox(height: 12),
          if (!android) FilledButton(onPressed: onRetry, child: const Text('Check again')),
        ]),
      ),
    );
  }
}
