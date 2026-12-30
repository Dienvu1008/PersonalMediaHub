import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../app/services.dart';
import '../../core/format.dart';
import '../../core/url_intake.dart';
import 'download_tile.dart';
import 'resolver_backend.dart';

/// Shows the "add download" dialog. [initialUrl] pre-fills the field and starts
/// inspecting it (used by URL intake from the clipboard, share intent, etc.).
Future<void> showAddDownloadDialog(BuildContext context, {String? initialUrl}) {
  return showDialog<void>(
    context: context,
    builder: (_) => AddDownloadDialog(initialUrl: initialUrl, services: ServicesScope.of(context)),
  );
}

class AddDownloadDialog extends StatefulWidget {
  const AddDownloadDialog({super.key, this.initialUrl, required this.services});
  final String? initialUrl;
  final AppServices services;

  @override
  State<AddDownloadDialog> createState() => _AddDownloadDialogState();
}

class _AddDownloadDialogState extends State<AddDownloadDialog> {
  late final TextEditingController _url = TextEditingController(text: widget.initialUrl ?? '');
  String? _error;
  bool _inspecting = false;
  bool _adding = false;
  CandidateView? _candidate;
  String? _inspectError;
  int _formatIndex = 0;
  String? _inspectedUrl;

  @override
  void initState() {
    super.initState();
    if (widget.initialUrl != null) _inspect();
  }

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final url = extractUrl(unwrapPmhScheme(data?.text));
    if (url == null) {
      setState(() => _error = 'The clipboard does not contain a web link.');
      return;
    }
    _url.text = url;
    await _inspect();
  }

  Future<void> _inspect() async {
    final url = extractUrl(unwrapPmhScheme(_url.text));
    if (url == null) {
      setState(() => _error = 'Enter a link starting with http:// or https://');
      return;
    }
    setState(() {
      _error = null;
      _inspecting = true;
      _candidate = null;
      _inspectError = null;
      _formatIndex = 0;
      _inspectedUrl = url;
    });
    try {
      final c = await widget.services.resolver.inspect(url);
      if (!mounted || _inspectedUrl != url) return;
      setState(() {
        _candidate = c;
        _inspecting = false;
      });
    } catch (e) {
      if (!mounted || _inspectedUrl != url) return;
      setState(() {
        _inspectError = _message(e);
        _inspecting = false;
      });
    }
  }

  static String _message(Object e) {
    var s = e.toString();
    s = s.replaceFirst(RegExp(r'^[A-Za-z]*Exception: '), '');
    return s.replaceFirst(RegExp(r'^AnyhowException\((.*)\)$', dotAll: true), r'$1');
  }

  Future<void> _download() async {
    final s = widget.services;
    final c = _candidate;
    final raw = extractUrl(unwrapPmhScheme(_url.text));
    if (raw == null) return;
    final format = (c != null && c.formats.isNotEmpty) ? c.formats[_formatIndex.clamp(0, c.formats.length - 1)] : null;
    final url = format?.url ?? raw;
    setState(() {
      _adding = true;
      _error = null;
    });
    final result = await s.downloads.add(url, s.settings.downloadDir, fileName: c?.fileName);
    if (!mounted) return;
    if (result == null) {
      setState(() {
        _adding = false;
        _error = s.downloads.lastError ?? 'The download could not be added.';
      });
      return;
    }
    if (result.duplicate) {
      final again = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Already in your downloads'),
          content: Text('"${result.download.fileName}" is already in the list. Download it again as a separate file?'),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('No')),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Download again')),
          ],
        ),
      );
      if (again == true) {
        await s.downloads.add(url, s.settings.downloadDir, fileName: c?.fileName, allowDuplicate: true);
      }
    }
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final c = _candidate;
    final canDownload = c != null && c.download == DownloadSupport.direct && !_adding;
    final canTryAnyway = c == null && _inspectError != null && !_adding && !_inspecting;

    return AlertDialog(
      title: const Text('Add download'),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              TextField(
                controller: _url,
                autofocus: widget.initialUrl == null,
                keyboardType: TextInputType.url,
                decoration: InputDecoration(
                  labelText: 'Link',
                  hintText: 'https://example.com/file.mp3',
                  errorText: _error,
                  suffixIcon: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      IconButton(
                        tooltip: 'Paste from clipboard',
                        icon: const Icon(Icons.content_paste),
                        onPressed: _paste,
                      ),
                      IconButton(
                        tooltip: 'Check link',
                        icon: const Icon(Icons.search),
                        onPressed: _inspecting ? null : _inspect,
                      ),
                    ],
                  ),
                ),
                onSubmitted: (_) => _inspect(),
              ),
              const SizedBox(height: 12),
              if (_inspecting)
                const Row(children: [
                  SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2)),
                  SizedBox(width: 12),
                  Text('Checking the link…'),
                ])
              else if (c != null)
                _CandidateCard(
                  candidate: c,
                  formatIndex: _formatIndex,
                  onFormat: (i) => setState(() => _formatIndex = i),
                )
              else if (_inspectError != null)
                _Notice(
                  icon: Icons.error_outline,
                  color: Theme.of(context).colorScheme.error,
                  text: _inspectError!,
                )
              else
                Text('Press Enter or the search button to check what can be downloaded.',
                    style: Theme.of(context).textTheme.bodySmall),
              const SizedBox(height: 12),
              Text('Saves to ${widget.services.settings.downloadDir}', style: Theme.of(context).textTheme.bodySmall),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(onPressed: _adding ? null : () => Navigator.pop(context), child: const Text('Cancel')),
        if (canTryAnyway)
          OutlinedButton(
            onPressed: () => _download(),
            child: const Text('Try downloading anyway'),
          ),
        Tooltip(
          message: canDownload || c == null
              ? ''
              : (c.restrictionReason ?? 'This link cannot be downloaded.'),
          child: FilledButton(
            onPressed: canDownload ? () => _download() : null,
            child: const Text('Download'),
          ),
        ),
      ],
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice({required this.icon, required this.text, this.color});
  final IconData icon;
  final String text;
  final Color? color;

  @override
  Widget build(BuildContext context) => Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Icon(icon, size: 18, color: color),
          const SizedBox(width: 8),
          Expanded(child: Text(text, style: TextStyle(color: color))),
        ],
      );
}

class _CandidateCard extends StatelessWidget {
  const _CandidateCard({required this.candidate, required this.formatIndex, required this.onFormat});
  final CandidateView candidate;
  final int formatIndex;
  final ValueChanged<int> onFormat;

  String get _kind => switch (candidate.kind) {
        MediaKind.audio => 'Audio',
        MediaKind.video => 'Video',
        MediaKind.image => 'Image',
        MediaKind.document => 'Document',
        MediaKind.archive => 'Archive',
        MediaKind.page => 'Web page',
        MediaKind.other => 'File',
      };

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final c = candidate;
    final supported = c.download == DownloadSupport.direct;
    final f = c.formats.isEmpty ? null : c.formats[formatIndex.clamp(0, c.formats.length - 1)];
    final resume = f?.supportsResume;
    return Card(
      margin: EdgeInsets.zero,
      color: theme.colorScheme.surfaceContainerHighest,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(iconForFile(c.fileName ?? c.title, f?.mimeType), color: theme.colorScheme.primary),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(c.title, maxLines: 2, overflow: TextOverflow.ellipsis, style: theme.textTheme.titleSmall),
                ),
              ],
            ),
            const SizedBox(height: 6),
            Text(
              [
                _kind,
                if (f?.sizeBytes != null) formatBytes(f!.sizeBytes!.toInt()),
                if (supported && resume == true) 'Can resume if interrupted',
                if (supported && resume == false) 'Cannot resume if interrupted',
              ].join('  •  '),
              style: theme.textTheme.bodySmall,
            ),
            if (c.formats.length > 1) ...[
              const SizedBox(height: 8),
              DropdownButton<int>(
                value: formatIndex.clamp(0, c.formats.length - 1),
                isExpanded: true,
                items: [
                  for (var i = 0; i < c.formats.length; i++)
                    DropdownMenuItem(value: i, child: Text(c.formats[i].label)),
                ],
                onChanged: (i) => onFormat(i ?? 0),
              ),
            ],
            if (!supported && c.restrictionReason != null) ...[
              const SizedBox(height: 8),
              _Notice(icon: Icons.info_outline, color: theme.colorScheme.tertiary, text: c.restrictionReason!),
            ],
            if (c.playback == PlaybackSupport.embeddedOfficial) ...[
              const SizedBox(height: 6),
              Text('Playback is available through the official embedded player.', style: theme.textTheme.bodySmall),
            ],
          ],
        ),
      ),
    );
  }
}
