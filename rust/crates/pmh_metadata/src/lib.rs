//! Local file indexing: classification, tag reading, quick hashing and directory scans.
//!
//! The scanner only reads files. It never deletes, moves or modifies user media.

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use pmh_domain::media::MediaType;
use pmh_storage::{Database, MediaQuery, MediaUpsert, StorageError};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub fn media_type_str(t: MediaType) -> &'static str {
    match t {
        MediaType::Audio => "audio",
        MediaType::Video => "video",
        MediaType::Image => "image",
        _ => "other",
    }
}

/// Classify by extension only. Content type is not trusted for local files.
pub fn classify(path: &Path) -> MediaType {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    match MediaType::from_mime("", name) {
        MediaType::Audio => MediaType::Audio,
        MediaType::Video => MediaType::Video,
        MediaType::Image => MediaType::Image,
        _ => MediaType::Other,
    }
}

fn mime_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// Files that are in-progress downloads or system clutter.
pub fn is_ignored(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with('.')
        || name.ends_with(".part")
        || name.ends_with(".tmp")
        || name.eq_ignore_ascii_case("thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

/// SHA-256 over size + first 64 KiB + last 64 KiB. Cheap and good enough to flag probable duplicates.
pub fn quick_hash(path: &Path) -> std::io::Result<String> {
    const CHUNK: u64 = 64 * 1024;
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(len.to_le_bytes());
    let mut buf = vec![0u8; CHUNK.min(len) as usize];
    f.read_exact(&mut buf)?;
    h.update(&buf);
    if len > CHUNK {
        let tail = CHUNK.min(len - CHUNK);
        f.seek(SeekFrom::Start(len - tail))?;
        let mut t = vec![0u8; tail as usize];
        f.read_exact(&mut t)?;
        h.update(&t);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

/// Read audio tags and duration. Failures (unknown or damaged files) yield empty tags.
pub fn read_tags(path: &Path) -> Tags {
    let Ok(tagged) = lofty::read_from_path(path) else {
        return Tags::default();
    };
    let dur = tagged.properties().duration().as_millis() as u64;
    let mut t = Tags {
        duration_ms: (dur > 0).then_some(dur),
        ..Default::default()
    };
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        t.title = tag
            .title()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        t.artist = tag
            .artist()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        t.album = tag
            .album()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    t
}

/// Embedded cover art bytes (first picture), if any. Capped to avoid huge allocations.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag.pictures().first()?;
    (pic.data().len() <= 8 * 1024 * 1024).then(|| pic.data().to_vec())
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Add or refresh one file in the library. Unchanged files (same size and mtime) are not re-read.
pub fn index_file(
    db: &Database,
    path: &Path,
    source_url: Option<&str>,
) -> Result<i64, StorageError> {
    let meta = std::fs::metadata(path).map_err(|e| {
        StorageError::Db(rusqlite::Error::InvalidParameterName(format!(
            "cannot read {}: {e}",
            path.display()
        )))
    })?;
    let path_str = path.to_string_lossy().to_string();
    let mtime = mtime_ms(&meta);

    if let Some(existing) = db.get_media_by_path(&path_str)? {
        if existing.size_bytes == meta.len() && existing.modified_at == mtime && !existing.missing {
            return Ok(existing.id);
        }
    }

    let kind = classify(path);
    let tags = if kind == MediaType::Audio {
        read_tags(path)
    } else {
        Tags::default()
    };
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();
    db.upsert_media(&MediaUpsert {
        path: path_str,
        file_name,
        media_type: media_type_str(kind).into(),
        mime_type: mime_for(path).map(str::to_string),
        size_bytes: meta.len(),
        modified_at: mtime,
        title: tags.title,
        artist: tags.artist,
        album: tags.album,
        duration_ms: tags.duration_ms,
        quick_hash: quick_hash(path).ok(),
        source_url: source_url.map(str::to_string),
    })
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub indexed: u32,
    pub marked_missing: u32,
    pub errors: u32,
}

fn walk(dir: &Path, recursive: bool, depth: u32, out: &mut Vec<PathBuf>, errors: &mut u32) {
    // Depth cap protects against symlink loops and pathological trees.
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        *errors += 1;
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if recursive && !is_ignored(&p) {
                walk(&p, recursive, depth + 1, out, errors);
            }
        } else if ft.is_file() && !is_ignored(&p) {
            out.push(p);
        }
    }
}

/// Index every file below `dir`, then flag library entries under `dir` whose file is gone.
/// Entries are flagged missing, never deleted, so a temporarily unmounted drive loses nothing.
pub fn scan_dir(db: &Database, dir: &Path, recursive: bool) -> Result<ScanReport, StorageError> {
    let mut files = Vec::new();
    let mut report = ScanReport::default();
    walk(dir, recursive, 0, &mut files, &mut report.errors);
    let mut seen: HashSet<String> = HashSet::new();
    for f in &files {
        match index_file(db, f, None) {
            Ok(_) => {
                report.indexed += 1;
                seen.insert(f.to_string_lossy().to_string());
            }
            Err(_) => report.errors += 1,
        }
    }
    // Only judge entries inside the scanned folder, and only when it is readable.
    if dir.is_dir() {
        let prefix = dir.to_string_lossy().to_string();
        for rec in db.query_media(&MediaQuery {
            include_missing: false,
            ..Default::default()
        })? {
            if rec.path.starts_with(&prefix)
                && !seen.contains(&rec.path)
                && !Path::new(&rec.path).exists()
            {
                db.set_missing(rec.id, true)?;
                report.marked_missing += 1;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        File::create(&p).unwrap().write_all(bytes).unwrap();
        p
    }

    #[test]
    fn classifies_by_extension() {
        assert_eq!(classify(Path::new("a/b.MP3")), MediaType::Audio);
        assert_eq!(classify(Path::new("clip.mkv")), MediaType::Video);
        assert_eq!(classify(Path::new("pic.webp")), MediaType::Image);
        assert_eq!(classify(Path::new("notes.txt")), MediaType::Other);
        assert_eq!(classify(Path::new("noext")), MediaType::Other);
    }

    #[test]
    fn ignores_partials_and_hidden() {
        assert!(is_ignored(Path::new("x/song.mp3.abc123.part")));
        assert!(is_ignored(Path::new("x/.DS_Store")));
        assert!(!is_ignored(Path::new("x/song.mp3")));
    }

    #[test]
    fn quick_hash_detects_equal_and_different_files() {
        let d = tempfile::tempdir().unwrap();
        let a = write(d.path(), "a.bin", &vec![1u8; 300_000]);
        let b = write(d.path(), "b.bin", &vec![1u8; 300_000]);
        let mut changed = vec![1u8; 300_000];
        *changed.last_mut().unwrap() = 9;
        let c = write(d.path(), "c.bin", &changed);
        assert_eq!(quick_hash(&a).unwrap(), quick_hash(&b).unwrap());
        assert_ne!(quick_hash(&a).unwrap(), quick_hash(&c).unwrap());
        let tiny = write(d.path(), "t.bin", b"x");
        assert!(quick_hash(&tiny).is_ok());
        let empty = write(d.path(), "e.bin", b"");
        assert!(quick_hash(&empty).is_ok());
    }

    #[test]
    fn garbage_audio_yields_empty_tags_without_panicking() {
        let d = tempfile::tempdir().unwrap();
        let p = write(d.path(), "broken.mp3", b"this is not audio at all");
        assert_eq!(read_tags(&p), Tags::default());
        assert!(read_cover(&p).is_none());
    }

    #[test]
    fn scan_indexes_recurses_and_flags_missing_files_without_deleting() {
        let db = Database::open_in_memory().unwrap();
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "song.mp3", b"not really mp3");
        write(d.path(), "sub/clip.mp4", b"video-ish");
        write(d.path(), "sub/cover.jpg", b"jpeg-ish");
        write(d.path(), "readme.txt", b"hello");
        write(d.path(), "partial.mp3.1234.part", b"half");

        let r = scan_dir(&db, d.path(), true).unwrap();
        assert_eq!(r.indexed, 4);
        let all = db.query_media(&MediaQuery::default()).unwrap();
        assert_eq!(all.len(), 4);
        assert!(all
            .iter()
            .any(|m| m.media_type == "video" && m.file_name == "clip.mp4"));
        assert!(all.iter().all(|m| !m.file_name.ends_with(".part")));

        // non-recursive scan does not see subfolders
        let flat = Database::open_in_memory().unwrap();
        assert_eq!(scan_dir(&flat, d.path(), false).unwrap().indexed, 2);

        // remove a file: flagged missing, record kept
        std::fs::remove_file(d.path().join("readme.txt")).unwrap();
        let r2 = scan_dir(&db, d.path(), true).unwrap();
        assert_eq!(r2.marked_missing, 1);
        assert_eq!(db.query_media(&MediaQuery::default()).unwrap().len(), 3);
        assert_eq!(
            db.query_media(&MediaQuery {
                include_missing: true,
                ..Default::default()
            })
            .unwrap()
            .len(),
            4
        );
    }

    #[test]
    fn rescan_skips_unchanged_files_and_detects_changes() {
        let db = Database::open_in_memory().unwrap();
        let d = tempfile::tempdir().unwrap();
        let p = write(d.path(), "a.png", b"one");
        let id = index_file(&db, &p, Some("https://x.test/a.png")).unwrap();
        assert_eq!(index_file(&db, &p, None).unwrap(), id);
        write(d.path(), "a.png", b"two-two");
        index_file(&db, &p, None).unwrap();
        let m = db.get_media(id).unwrap().unwrap();
        assert_eq!(m.size_bytes, 7);
        assert_eq!(
            m.source_url.as_deref(),
            Some("https://x.test/a.png"),
            "source url survives re-index"
        );
    }
}
