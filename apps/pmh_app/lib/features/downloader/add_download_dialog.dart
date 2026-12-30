import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../app/services.dart';
import '../../core/format.dart';
import '../../core/url_intake.dart';

/// Shows the "add download" dialog. [initialUrl] pre-fills the field
/// (used by URL intake from the clipboard, share intent, etc.).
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
  late final TextEditingController _url =
      TextEditingController(text: widget.initialUrl ?? '');
  String? _error;
  bool _busy = false;

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    final url = extractUrl(unwrapPmhScheme(data?.text));
    setState(() {
      if (url == null) {
        _error = 'The clipboard does not contain a web link.';
      } else {
        _url.text = url;
        _error = null;
      }
    });
  }

  Future<void> _submit() async {
    final url = extractUrl(unwrapPmhScheme(_url.text));
    if (url == null) {
      setState(() => _error = 'Enter a link starting with http:// or https://');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    final s = widget.services;
    final result = await s.downloads.add(url, s.settings.downloadDir);
    if (!mounted) return;
    if (result == null) {
      setState(() {
        _busy = false;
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
        await s.downloads.add(url, s.settings.downloadDir, allowDuplicate: true);
      }
    }
    if (mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Add download'),
      content: SizedBox(
        width: 480,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            TextField(
              controller: _url,
              autofocus: true,
              keyboardType: TextInputType.url,
              decoration: InputDecoration(
                labelText: 'File link',
                hintText: 'https://example.com/file.mp3',
                errorText: _error,
                suffixIcon: IconButton(
                  tooltip: 'Paste from clipboard',
                  icon: const Icon(Icons.content_paste),
                  onPressed: _paste,
                ),
              ),
              onSubmitted: (_) => _submit(),
            ),
            const SizedBox(height: 12),
            Text('Saves to ${widget.services.settings.downloadDir}',
                style: Theme.of(context).textTheme.bodySmall),
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: _busy ? null : () => Navigator.pop(context), child: const Text('Cancel')),
        FilledButton(onPressed: _busy ? null : _submit, child: const Text('Download')),
      ],
    );
  }
}
