//! Normalized description of something a source adapter found at a URL.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaType {
    Audio,
    Video,
    Image,
    Document,
    Archive,
    /// A web page, not a file.
    Page,
    Other,
}

impl MediaType {
    pub fn from_mime(mime: &str, file_name: &str) -> MediaType {
        let m = mime.to_ascii_lowercase();
        if m.starts_with("audio/") {
            return MediaType::Audio;
        }
        if m.starts_with("video/") {
            return MediaType::Video;
        }
        if m.starts_with("image/") {
            return MediaType::Image;
        }
        if m.starts_with("text/html") || m.starts_with("application/xhtml") {
            return MediaType::Page;
        }
        let ext = file_name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "mp3" | "m4a" | "aac" | "flac" | "wav" | "ogg" | "opus" | "wma" => MediaType::Audio,
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" => MediaType::Video,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" => MediaType::Image,
            "pdf" | "epub" | "txt" | "doc" | "docx" => MediaType::Document,
            "zip" | "7z" | "rar" | "tar" | "gz" => MediaType::Archive,
            _ => MediaType::Other,
        }
    }
}

/// What PMH can do with a candidate, stated explicitly (never assumed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadCapability {
    /// A plain HTTP(S) file transfer is possible.
    Direct,
    /// Downloading is not offered for this source (see `restriction_reason`).
    Unsupported,
    /// Could not be determined (e.g. server did not answer).
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackCapability {
    /// Plays from the local file after download.
    LocalFile,
    /// Plays through the provider's official embedded player.
    EmbeddedOfficial,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaFormat {
    pub id: String,
    pub label: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub url: String,
    pub supports_resume: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaCandidate {
    pub id: String,
    pub source_id: String,
    pub source_url: String,
    pub title: String,
    pub media_type: MediaType,
    pub thumbnail: Option<String>,
    pub duration_secs: Option<u64>,
    pub formats: Vec<MediaFormat>,
    pub download: DownloadCapability,
    pub playback: PlaybackCapability,
    /// Human-readable reason when downloading is unavailable.
    pub restriction_reason: Option<String>,
    /// Suggested file name for a download.
    pub file_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_mime_then_extension() {
        assert_eq!(MediaType::from_mime("audio/mpeg", "x"), MediaType::Audio);
        assert_eq!(
            MediaType::from_mime("application/octet-stream", "a.MKV"),
            MediaType::Video
        );
        assert_eq!(
            MediaType::from_mime("text/html; charset=utf-8", "index"),
            MediaType::Page
        );
        assert_eq!(
            MediaType::from_mime("application/octet-stream", "blob"),
            MediaType::Other
        );
    }
}
