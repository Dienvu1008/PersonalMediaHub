import '../../src/rust/api/browser.dart' as rust;
import '../../src/rust/api/browser.dart' show BookmarkItem, HistoryItem;

export '../../src/rust/api/browser.dart' show BookmarkItem, HistoryItem;

/// Local browsing history and bookmarks (fakeable in tests).
abstract class BrowserStore {
  Future<void> recordVisit(String url, String title);
  Future<List<HistoryItem>> history({int limit = 200});
  Future<void> deleteHistoryItem(int id);
  Future<void> clearHistory();
  Future<void> addBookmark(String url, String title);
  Future<void> removeBookmark(String url);
  Future<bool> isBookmarked(String url);
  Future<List<BookmarkItem>> bookmarks();
}

class RustBrowserStore implements BrowserStore {
  @override
  Future<void> recordVisit(String url, String title) => rust.recordVisit(url: url, title: title);
  @override
  Future<List<HistoryItem>> history({int limit = 200}) => rust.listHistory(limit: limit);
  @override
  Future<void> deleteHistoryItem(int id) => rust.deleteHistoryItem(id: id);
  @override
  Future<void> clearHistory() => rust.clearHistory();
  @override
  Future<void> addBookmark(String url, String title) => rust.addBookmark(url: url, title: title);
  @override
  Future<void> removeBookmark(String url) => rust.removeBookmark(url: url);
  @override
  Future<bool> isBookmarked(String url) => rust.isBookmarked(url: url);
  @override
  Future<List<BookmarkItem>> bookmarks() => rust.listBookmarks();
}
