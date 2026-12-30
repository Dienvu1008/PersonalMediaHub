import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_inappwebview/flutter_inappwebview.dart';
import 'package:url_launcher/url_launcher.dart';

import '../../app/services.dart';
import '../../core/url_intake.dart';
import 'browser_logic.dart';
import 'browser_store.dart';

const _maxTabs = 6;

class _TabState {
  _TabState(this.id);
  final int id;
  String url = '';
  String title = 'New tab';
  double progress = 0;
  bool canGoBack = false;
  bool canGoForward = false;
  bool loading = false;
  bool bookmarked = false;
  List<MediaHit> hits = const [];
  InAppWebViewController? controller;
  final urlField = TextEditingController();
}

/// Embedded browser (WebView2 on Windows, Android WebView on Android).
class BrowserPage extends StatefulWidget {
  const BrowserPage({super.key, this.initialUrl});
  final String? initialUrl;

  @override
  State<BrowserPage> createState() => _BrowserPageState();
}

class _BrowserPageState extends State<BrowserPage> with AutomaticKeepAliveClientMixin {
  final _tabs = <_TabState>[];
  int _current = 0;
  int _nextId = 1;

  @override
  bool get wantKeepAlive => true;

  @override
  void initState() {
    super.initState();
    _newTab(url: widget.initialUrl);
  }

  @override
  void dispose() {
    for (final t in _tabs) {
      t.urlField.dispose();
    }
    super.dispose();
  }

  _TabState get _tab => _tabs[_current];

  /// Lets child views trigger a rebuild of the browser page.
  void update(VoidCallback fn) {
    if (mounted) setState(fn);
  }

  void _newTab({String? url}) {
    if (_tabs.length >= _maxTabs) {
      ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('Close a tab before opening another.')));
      return;
    }
    final t = _TabState(_nextId++);
    if (url != null) {
      t.url = url;
      t.urlField.text = url;
    }
    setState(() {
      _tabs.add(t);
      _current = _tabs.length - 1;
    });
  }

  void _closeTab(int i) {
    if (_tabs.length == 1) {
      setState(() {
        _tabs[0].controller = null;
        _tabs[0]
          ..url = ''
          ..title = 'New tab'
          ..hits = const []
          ..urlField.clear();
        _tabs[0] = _TabState(_nextId++);
      });
      return;
    }
    setState(() {
      _tabs.removeAt(i).urlField.dispose();
      if (_current >= _tabs.length) _current = _tabs.length - 1;
      if (i < _current) _current--;
    });
  }

  void _go(String input) {
    final url = normalizeAddress(input);
    if (url.isEmpty) return;
    final t = _tab;
    setState(() {
      t.url = url;
      t.urlField.text = url;
    });
    t.controller?.loadUrl(urlRequest: URLRequest(url: WebUri(url)));
  }

  Future<void> _refreshState(_TabState t) async {
    final c = t.controller;
    if (c == null) return;
    final store = ServicesScope.of(context).browserStore;
    final back = await c.canGoBack();
    final fwd = await c.canGoForward();
    final bm = t.url.isEmpty ? false : await store.isBookmarked(t.url);
    if (!mounted) return;
    setState(() {
      t.canGoBack = back;
      t.canGoForward = fwd;
      t.bookmarked = bm;
    });
  }

  Future<void> _scan(_TabState t) async {
    final c = t.controller;
    if (c == null) return;
    try {
      final raw = await c.evaluateJavascript(source: mediaScanScript);
      if (!mounted) return;
      setState(() => t.hits = parseMediaHits(raw));
    } catch (_) {
      // Page navigated away or scripting is blocked; keep previous results.
    }
  }

  Future<void> _toggleBookmark() async {
    final s = ServicesScope.of(context);
    final t = _tab;
    if (t.url.isEmpty) return;
    if (t.bookmarked) {
      await s.browserStore.removeBookmark(t.url);
    } else {
      await s.browserStore.addBookmark(t.url, t.title);
    }
    await _refreshState(t);
  }

  void _sendToDownloader(String url) {
    ServicesScope.of(context).intake.submit(url, IntakeSource.browser);
  }

  void _showMedia() {
    final t = _tab;
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (ctx) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.6,
        builder: (_, scroll) => Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Text('Media found on this page', style: Theme.of(ctx).textTheme.titleMedium),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
              child: Text(
                'These are links the page points to. PMH checks each one before it can be downloaded; many are streams or protected and will be reported as unsupported.',
                style: Theme.of(ctx).textTheme.bodySmall,
              ),
            ),
            Expanded(
              child: t.hits.isEmpty
                  ? const Center(child: Text('No media links were found on this page.'))
                  : ListView.builder(
                      controller: scroll,
                      itemCount: t.hits.length,
                      itemBuilder: (_, i) {
                        final h = t.hits[i];
                        return ListTile(
                          leading: Icon(switch (h.kind) {
                            'video' => Icons.movie,
                            'audio' => Icons.audiotrack,
                            _ => Icons.link,
                          }),
                          title: Text(h.label.isEmpty ? Uri.parse(h.url).pathSegments.lastOrNull ?? h.url : h.label,
                              maxLines: 1, overflow: TextOverflow.ellipsis),
                          subtitle: Text(h.url, maxLines: 1, overflow: TextOverflow.ellipsis),
                          trailing: IconButton(
                            tooltip: 'Check and download',
                            icon: const Icon(Icons.download),
                            onPressed: () {
                              Navigator.pop(ctx);
                              _sendToDownloader(h.url);
                            },
                          ),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _showList({required bool bookmarks}) async {
    final s = ServicesScope.of(context);
    var history = bookmarks ? <HistoryItem>[] : await s.browserStore.history();
    var marks = bookmarks ? await s.browserStore.bookmarks() : <BookmarkItem>[];
    if (!mounted) return;
    await showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setSheet) {
          final empty = bookmarks ? marks.isEmpty : history.isEmpty;
          return SizedBox(
            height: MediaQuery.sizeOf(ctx).height * 0.7,
            child: Column(
              children: [
                ListTile(
                  title: Text(bookmarks ? 'Bookmarks' : 'History', style: Theme.of(ctx).textTheme.titleMedium),
                  trailing: bookmarks
                      ? null
                      : TextButton(
                          onPressed: empty
                              ? null
                              : () async {
                                  await s.browserStore.clearHistory();
                                  setSheet(() => history = []);
                                },
                          child: const Text('Clear all'),
                        ),
                ),
                Expanded(
                  child: empty
                      ? Center(child: Text(bookmarks ? 'No bookmarks yet.' : 'No browsing history.'))
                      : ListView(
                          children: [
                            if (bookmarks)
                              for (final b in marks)
                                ListTile(
                                  title: Text(b.title.isEmpty ? b.url : b.title, maxLines: 1, overflow: TextOverflow.ellipsis),
                                  subtitle: Text(b.url, maxLines: 1, overflow: TextOverflow.ellipsis),
                                  onTap: () {
                                    Navigator.pop(ctx);
                                    _go(b.url);
                                  },
                                  trailing: IconButton(
                                    tooltip: 'Remove bookmark',
                                    icon: const Icon(Icons.delete_outline),
                                    onPressed: () async {
                                      await s.browserStore.removeBookmark(b.url);
                                      final m = await s.browserStore.bookmarks();
                                      setSheet(() => marks = m);
                                    },
                                  ),
                                )
                            else
                              for (final h in history)
                                ListTile(
                                  title: Text(h.title.isEmpty ? h.url : h.title, maxLines: 1, overflow: TextOverflow.ellipsis),
                                  subtitle: Text(h.url, maxLines: 1, overflow: TextOverflow.ellipsis),
                                  onTap: () {
                                    Navigator.pop(ctx);
                                    _go(h.url);
                                  },
                                  trailing: IconButton(
                                    tooltip: 'Remove from history',
                                    icon: const Icon(Icons.close),
                                    onPressed: () async {
                                      await s.browserStore.deleteHistoryItem(h.id);
                                      final m = await s.browserStore.history();
                                      setSheet(() => history = m);
                                    },
                                  ),
                                ),
                          ],
                        ),
                ),
              ],
            ),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final t = _tab;
    return Scaffold(
      appBar: AppBar(
        toolbarHeight: 56,
        titleSpacing: 0,
        automaticallyImplyLeading: false,
        title: Row(
          children: [
            IconButton(
              tooltip: 'Back',
              icon: const Icon(Icons.arrow_back),
              onPressed: t.canGoBack ? () => t.controller?.goBack() : null,
            ),
            IconButton(
              tooltip: 'Forward',
              icon: const Icon(Icons.arrow_forward),
              onPressed: t.canGoForward ? () => t.controller?.goForward() : null,
            ),
            IconButton(
              tooltip: t.loading ? 'Stop' : 'Reload',
              icon: Icon(t.loading ? Icons.close : Icons.refresh),
              onPressed: t.url.isEmpty ? null : () => t.loading ? t.controller?.stopLoading() : t.controller?.reload(),
            ),
            Expanded(
              child: TextField(
                controller: t.urlField,
                keyboardType: TextInputType.url,
                textInputAction: TextInputAction.go,
                decoration: InputDecoration(
                  isDense: true,
                  hintText: 'Search or enter a web address',
                  border: const OutlineInputBorder(borderRadius: BorderRadius.all(Radius.circular(24))),
                  contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                  suffixIcon: IconButton(
                    tooltip: 'Paste and go',
                    icon: const Icon(Icons.content_paste, size: 20),
                    onPressed: () async {
                      final d = await Clipboard.getData(Clipboard.kTextPlain);
                      if (d?.text != null) _go(d!.text!);
                    },
                  ),
                ),
                onSubmitted: _go,
              ),
            ),
            IconButton(
              tooltip: t.bookmarked ? 'Remove bookmark' : 'Bookmark this page',
              icon: Icon(t.bookmarked ? Icons.star : Icons.star_border),
              onPressed: t.url.isEmpty ? null : _toggleBookmark,
            ),
            IconButton(
              tooltip: 'Media found on this page',
              icon: Badge(
                isLabelVisible: t.hits.isNotEmpty,
                label: Text('${t.hits.length}'),
                child: const Icon(Icons.video_library_outlined),
              ),
              onPressed: t.url.isEmpty ? null : _showMedia,
            ),
            PopupMenuButton<String>(
              tooltip: 'More',
              onSelected: (v) async {
                switch (v) {
                  case 'download_page':
                    _sendToDownloader(t.url);
                  case 'copy':
                    await Clipboard.setData(ClipboardData(text: t.url));
                  case 'external':
                    await launchUrl(Uri.parse(t.url), mode: LaunchMode.externalApplication);
                  case 'bookmarks':
                    await _showList(bookmarks: true);
                  case 'history':
                    await _showList(bookmarks: false);
                  case 'rescan':
                    await _scan(t);
                }
              },
              itemBuilder: (_) => [
                PopupMenuItem(value: 'download_page', enabled: t.url.isNotEmpty, child: const Text('Download this link')),
                PopupMenuItem(value: 'rescan', enabled: t.url.isNotEmpty, child: const Text('Scan page for media')),
                PopupMenuItem(value: 'copy', enabled: t.url.isNotEmpty, child: const Text('Copy address')),
                PopupMenuItem(value: 'external', enabled: t.url.isNotEmpty, child: const Text('Open in system browser')),
                const PopupMenuDivider(),
                const PopupMenuItem(value: 'bookmarks', child: Text('Bookmarks')),
                const PopupMenuItem(value: 'history', child: Text('History')),
              ],
            ),
          ],
        ),
        bottom: PreferredSize(
          preferredSize: const Size.fromHeight(44),
          child: SizedBox(
            height: 44,
            child: Row(
              children: [
                Expanded(
                  child: ListView.builder(
                    scrollDirection: Axis.horizontal,
                    itemCount: _tabs.length,
                    itemBuilder: (_, i) => Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 4),
                      child: InputChip(
                        label: ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 140),
                          child: Text(_tabs[i].title, overflow: TextOverflow.ellipsis),
                        ),
                        selected: i == _current,
                        onSelected: (_) => setState(() => _current = i),
                        onDeleted: () => _closeTab(i),
                        deleteButtonTooltipMessage: 'Close tab',
                      ),
                    ),
                  ),
                ),
                IconButton(tooltip: 'New tab', icon: const Icon(Icons.add), onPressed: () => _newTab()),
              ],
            ),
          ),
        ),
      ),
      body: Column(
        children: [
          if (t.loading) LinearProgressIndicator(value: t.progress > 0 && t.progress < 1 ? t.progress : null, minHeight: 2),
          Expanded(
            child: IndexedStack(
              index: _current,
              children: [for (final tab in _tabs) _TabView(key: ValueKey(tab.id), tab: tab, host: this)],
            ),
          ),
        ],
      ),
    );
  }
}

class _TabView extends StatelessWidget {
  const _TabView({super.key, required this.tab, required this.host});
  final _TabState tab;
  final _BrowserPageState host;

  @override
  Widget build(BuildContext context) {
    if (tab.url.isEmpty) return _StartView(onOpen: host._go);
    return InAppWebView(
      initialUrlRequest: URLRequest(url: WebUri(tab.url)),
      initialSettings: InAppWebViewSettings(
        javaScriptEnabled: true,
        isInspectable: false,
        // Embedded pages must not read local files.
        allowFileAccessFromFileURLs: false,
        allowUniversalAccessFromFileURLs: false,
        useShouldOverrideUrlLoading: true,
        supportMultipleWindows: true,
        javaScriptCanOpenWindowsAutomatically: false,
      ),
      onWebViewCreated: (c) {
        tab.controller = c;
      },
      shouldOverrideUrlLoading: (c, action) async {
        final scheme = action.request.url?.scheme ?? '';
        if (scheme == 'http' || scheme == 'https' || scheme == 'about') return NavigationActionPolicy.ALLOW;
        // Links such as intent:, market:, mailto: are not loaded inside the app.
        return NavigationActionPolicy.CANCEL;
      },
      onCreateWindow: (c, action) async {
        final u = action.request.url?.toString();
        if (u != null) host._newTab(url: u);
        return true;
      },
      onLoadStart: (c, url) {
        host.update(() {
          tab.loading = true;
          tab.hits = const [];
          if (url != null) {
            tab.url = url.toString();
            tab.urlField.text = tab.url;
          }
        });
      },
      onProgressChanged: (c, p) => host.update(() => tab.progress = p / 100),
      onTitleChanged: (c, title) {
        if (title != null && title.isNotEmpty) host.update(() => tab.title = title);
      },
      onLoadStop: (c, url) async {
        host.update(() => tab.loading = false);
        final u = url?.toString() ?? tab.url;
        final title = await c.getTitle() ?? '';
        if (title.isNotEmpty) host.update(() => tab.title = title);
        // History is recorded only after a completed load.
        // ignore: use_build_context_synchronously
        final store = ServicesScope.of(host.context).browserStore;
        await store.recordVisit(u, title).catchError((_) {});
        await host._refreshState(tab);
        await host._scan(tab);
      },
      onUpdateVisitedHistory: (c, url, isReload) {
        if (url != null) {
          host.update(() {
            tab.url = url.toString();
            tab.urlField.text = tab.url;
          });
          host._refreshState(tab);
        }
      },
      onDownloadStarting: (c, req) {
        // The page started a file download: cancel the WebView's own download and hand the link
        // to the common intake so the resolver and download engine handle it (resume, queue).
        host._sendToDownloader(req.url.toString());
        return DownloadStartResponse(handled: true, action: DownloadStartResponseAction.CANCEL);
      },
    );
  }
}

class _StartView extends StatelessWidget {
  const _StartView({required this.onOpen});
  final ValueChanged<String> onOpen;

  @override
  Widget build(BuildContext context) {
    final s = ServicesScope.of(context);
    return FutureBuilder<List<BookmarkItem>>(
      future: s.browserStore.bookmarks(),
      builder: (context, snap) {
        final marks = snap.data ?? const <BookmarkItem>[];
        return ListView(
          padding: const EdgeInsets.all(16),
          children: [
            Text('Browse', style: Theme.of(context).textTheme.headlineSmall),
            const SizedBox(height: 4),
            const Text('Type an address or a search above. Open a page, then use the media button to see links PMH can check for download.'),
            const SizedBox(height: 16),
            if (marks.isEmpty)
              const Text('Bookmarks you add will appear here.')
            else ...[
              Text('Bookmarks', style: Theme.of(context).textTheme.titleMedium),
              for (final b in marks.take(12))
                ListTile(
                  leading: const Icon(Icons.star_outline),
                  title: Text(b.title.isEmpty ? b.url : b.title, maxLines: 1, overflow: TextOverflow.ellipsis),
                  subtitle: Text(b.url, maxLines: 1, overflow: TextOverflow.ellipsis),
                  onTap: () => onOpen(b.url),
                ),
            ],
          ],
        );
      },
    );
  }
}
