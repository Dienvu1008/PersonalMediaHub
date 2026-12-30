//! File-name derivation and sanitization. All remote-supplied names are untrusted.

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const MAX_LEN: usize = 150;

/// Produce a safe single-component file name (no separators, no traversal,
/// no Windows-reserved names, bounded length). Never returns an empty string.
pub fn sanitize_file_name(raw: &str) -> String {
    // Keep only the last path component, whatever separator style was used.
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let mut out: String = last
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    out = out.trim().trim_matches('.').trim().to_string();
    if out.is_empty() {
        return "download".to_string();
    }
    // Windows reserved device names (with or without extension).
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    if out.chars().count() > MAX_LEN {
        // Preserve a short extension if there is one.
        let (stem, ext) = match out.rfind('.') {
            Some(i) if out.len() - i <= 10 => (&out[..i], &out[i..]),
            _ => (out.as_str(), ""),
        };
        let keep = MAX_LEN.saturating_sub(ext.chars().count());
        let stem: String = stem.chars().take(keep).collect();
        out = format!("{stem}{ext}");
    }
    out
}

/// Extract a file name from a `Content-Disposition` header value.
pub fn file_name_from_content_disposition(value: &str) -> Option<String> {
    // RFC 5987 form first: filename*=UTF-8''percent%20encoded
    for part in value.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename*=") {
            let v = &part["filename*=".len()..];
            if let Some(idx) = v.find("''") {
                let decoded = percent_decode(&v[idx + 2..]);
                if !decoded.is_empty() {
                    return Some(decoded);
                }
            }
        }
    }
    for part in value.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename=") {
            let v = part["filename=".len()..].trim().trim_matches('"');
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Last path segment of a URL, percent-decoded.
pub fn file_name_from_url(url: &url::Url) -> Option<String> {
    let seg = url.path_segments()?.filter(|s| !s.is_empty()).last()?;
    let d = percent_decode(seg);
    if d.is_empty() {
        None
    } else {
        Some(d)
    }
}

pub fn extension_for_mime(mime: &str) -> Option<&'static str> {
    let m = mime.split(';').next()?.trim().to_ascii_lowercase();
    Some(match m.as_str() {
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "application/pdf" => "pdf",
        "application/zip" => "zip",
        _ => return None,
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(v) = h.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_traversal_and_separators() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("..\\..\\win.ini"), "win.ini");
        assert_eq!(sanitize_file_name(".."), "download");
        assert_eq!(sanitize_file_name(""), "download");
    }

    #[test]
    fn replaces_illegal_chars_and_reserved_names() {
        assert_eq!(sanitize_file_name("a:b*c?.mp3"), "a_b_c_.mp3");
        assert_eq!(sanitize_file_name("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_file_name("nul"), "_nul");
    }

    #[test]
    fn bounds_length_keeping_extension() {
        let n = format!("{}.mp3", "a".repeat(400));
        let s = sanitize_file_name(&n);
        assert!(s.chars().count() <= 150);
        assert!(s.ends_with(".mp3"));
    }

    #[test]
    fn content_disposition_variants() {
        assert_eq!(
            file_name_from_content_disposition("attachment; filename=\"a b.mp3\""),
            Some("a b.mp3".into())
        );
        assert_eq!(
            file_name_from_content_disposition("attachment; filename*=UTF-8''na%C3%AFve.mp3"),
            Some("naïve.mp3".into())
        );
        assert_eq!(file_name_from_content_disposition("inline"), None);
    }

    #[test]
    fn url_names() {
        let u = url::Url::parse("https://x.test/dir/My%20Song.mp3?token=1").unwrap();
        assert_eq!(file_name_from_url(&u), Some("My Song.mp3".into()));
        let u = url::Url::parse("https://x.test/").unwrap();
        assert_eq!(file_name_from_url(&u), None);
    }
}
