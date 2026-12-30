//! Flutter-facing API of the source resolver.

use pmh_domain::media::{DownloadCapability, MediaCandidate, MediaType, PlaybackCapability};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Audio,
    Video,
    Image,
    Document,
    Archive,
    /// A web page, not a file.
    Page,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadSupport {
    Direct,
    Unsupported,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackSupport {
    LocalFile,
    EmbeddedOfficial,
    None,
}

#[derive(Debug, Clone)]
pub struct FormatView {
    pub id: String,
    pub label: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<u64>,
    pub url: String,
    /// `None` when unknown.
    pub supports_resume: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CandidateView {
    pub source_id: String,
    pub source_url: String,
    pub title: String,
    pub kind: MediaKind,
    pub thumbnail: Option<String>,
    pub duration_secs: Option<u64>,
    pub formats: Vec<FormatView>,
    pub download: DownloadSupport,
    pub playback: PlaybackSupport,
    pub restriction_reason: Option<String>,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdapterView {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

impl From<MediaCandidate> for CandidateView {
    fn from(c: MediaCandidate) -> Self {
        CandidateView {
            source_id: c.source_id,
            source_url: c.source_url,
            title: c.title,
            kind: match c.media_type {
                MediaType::Audio => MediaKind::Audio,
                MediaType::Video => MediaKind::Video,
                MediaType::Image => MediaKind::Image,
                MediaType::Document => MediaKind::Document,
                MediaType::Archive => MediaKind::Archive,
                MediaType::Page => MediaKind::Page,
                MediaType::Other => MediaKind::Other,
            },
            thumbnail: c.thumbnail,
            duration_secs: c.duration_secs,
            formats: c
                .formats
                .into_iter()
                .map(|f| FormatView {
                    id: f.id,
                    label: f.label,
                    mime_type: f.mime_type,
                    size_bytes: f.size_bytes,
                    url: f.url,
                    supports_resume: f.supports_resume,
                })
                .collect(),
            download: match c.download {
                DownloadCapability::Direct => DownloadSupport::Direct,
                DownloadCapability::Unsupported => DownloadSupport::Unsupported,
                DownloadCapability::Unknown => DownloadSupport::Unknown,
            },
            playback: match c.playback {
                PlaybackCapability::LocalFile => PlaybackSupport::LocalFile,
                PlaybackCapability::EmbeddedOfficial => PlaybackSupport::EmbeddedOfficial,
                PlaybackCapability::None => PlaybackSupport::None,
            },
            restriction_reason: c.restriction_reason,
            file_name: c.file_name,
        }
    }
}

/// Describe what PMH can do with a link. Errors carry a user-readable message.
pub async fn inspect_url(url: String) -> Result<CandidateView, String> {
    let engine = crate::engine::get()?;
    engine
        .resolver
        .inspect(&url)
        .await
        .map(Into::into)
        .map_err(|e| e.message)
}

pub async fn list_adapters() -> Result<Vec<AdapterView>, String> {
    let engine = crate::engine::get()?;
    Ok(engine
        .resolver
        .adapters()
        .into_iter()
        .map(|a| AdapterView {
            id: a.id,
            name: a.name,
            enabled: a.enabled,
        })
        .collect())
}

pub async fn set_adapter_enabled(id: String, enabled: bool) -> Result<(), String> {
    crate::engine::get()?.resolver.set_enabled(&id, enabled);
    Ok(())
}
