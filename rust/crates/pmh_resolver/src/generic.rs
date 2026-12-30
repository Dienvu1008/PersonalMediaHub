use crate::html;
use crate::{ResolveContext, SourceAdapter};
use async_trait::async_trait;
use futures_util::StreamExt;
use pmh_domain::filename::{
    file_name_from_content_disposition, file_name_from_url, sanitize_file_name,
};
use pmh_domain::media::*;
use pmh_domain::{ErrorKind, PmhError};
use pmh_net::{get_following_redirects, header_str, hv, parse_content_range, status_to_error};
use reqwest::header::{
    HeaderMap, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE,
    ETAG, LAST_MODIFIED, RANGE,
};
use reqwest::StatusCode;
use url::Url;

const MAX_PAGE_BYTES: usize = 256 * 1024;

/// Handles any http(s) URL: reports what the server says about the resource.
/// Used for direct audio, video, image and file links.
pub struct GenericHttpAdapter;

#[async_trait]
impl SourceAdapter for GenericHttpAdapter {
    fn id(&self) -> &'static str {
        "generic_http"
    }

    fn name(&self) -> &'static str {
        "Direct link"
    }

    fn can_handle(&self, url: &Url) -> bool {
        matches!(url.scheme(), "http" | "https")
    }

    async fn inspect(&self, ctx: &ResolveContext, url: &Url) -> Result<MediaCandidate, PmhError> {
        // A one-byte ranged GET yields size (Content-Range), type, name and range support
        // without relying on HEAD, which many servers mishandle.
        let mut h = HeaderMap::new();
        h.insert(RANGE, hv("bytes=0-0").unwrap());
        let (resp, final_url) = get_following_redirects(&ctx.client, url, &h, &ctx.net).await?;
        let status = resp.status();
        if status != StatusCode::OK
            && status != StatusCode::PARTIAL_CONTENT
            && status != StatusCode::RANGE_NOT_SATISFIABLE
        {
            return Err(status_to_error(status, resp.headers()));
        }
        let rh = resp.headers().clone();
        let mime = header_str(&rh, CONTENT_TYPE).map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        });

        let size = if status == StatusCode::PARTIAL_CONTENT {
            header_str(&rh, CONTENT_RANGE)
                .and_then(|v| parse_content_range(&v))
                .and_then(|r| r.total)
        } else if status == StatusCode::RANGE_NOT_SATISFIABLE {
            header_str(&rh, CONTENT_RANGE)
                .and_then(|v| v.rsplit('/').next().and_then(|t| t.parse().ok()))
        } else {
            header_str(&rh, CONTENT_LENGTH).and_then(|v| v.parse().ok())
        };
        let resumable = if status == StatusCode::PARTIAL_CONTENT {
            Some(true)
        } else {
            Some(
                header_str(&rh, ACCEPT_RANGES)
                    .map(|v| v.eq_ignore_ascii_case("bytes"))
                    .unwrap_or(false),
            )
        };
        let validators =
            header_str(&rh, ETAG).is_some() || header_str(&rh, LAST_MODIFIED).is_some();
        let resume_ok = resumable.map(|r| r && validators);

        let raw_name = header_str(&rh, CONTENT_DISPOSITION)
            .and_then(|v| file_name_from_content_disposition(&v))
            .or_else(|| file_name_from_url(&final_url))
            .or_else(|| file_name_from_url(url))
            .unwrap_or_else(|| final_url.host_str().unwrap_or("download").to_string());
        let file_name = sanitize_file_name(&raw_name);
        let media_type = MediaType::from_mime(mime.as_deref().unwrap_or(""), &file_name);

        if media_type == MediaType::Page && status != StatusCode::PARTIAL_CONTENT {
            return page_candidate(ctx, url, &final_url).await;
        }
        if media_type == MediaType::Page {
            // Some servers answer ranged requests for pages too; still a page.
            return page_candidate(ctx, url, &final_url).await;
        }

        let id = format!("generic:{}", url);
        Ok(MediaCandidate {
            id,
            source_id: "generic_http".into(),
            source_url: url.to_string(),
            title: file_name.clone(),
            media_type,
            thumbnail: if media_type == MediaType::Image {
                Some(final_url.to_string())
            } else {
                None
            },
            duration_secs: None,
            formats: vec![MediaFormat {
                id: "original".into(),
                label: match size {
                    Some(s) => format!("Original file ({})", human_size(s)),
                    None => "Original file".into(),
                },
                mime_type: mime,
                size_bytes: size,
                url: url.to_string(),
                supports_resume: resume_ok,
            }],
            download: DownloadCapability::Direct,
            playback: match media_type {
                MediaType::Audio | MediaType::Video => PlaybackCapability::LocalFile,
                _ => PlaybackCapability::None,
            },
            restriction_reason: None,
            file_name: Some(file_name),
        })
    }
}

/// HTML page: read bounded metadata. A page is not a downloadable media file.
async fn page_candidate(
    ctx: &ResolveContext,
    url: &Url,
    final_url: &Url,
) -> Result<MediaCandidate, PmhError> {
    let meta = fetch_page_meta(ctx, final_url).await.unwrap_or_default();
    let title = meta
        .og_title
        .or(meta.title)
        .unwrap_or_else(|| final_url.host_str().unwrap_or("Web page").to_string());
    Ok(MediaCandidate {
        id: format!("page:{url}"),
        source_id: "generic_http".into(),
        source_url: url.to_string(),
        title,
        media_type: MediaType::Page,
        thumbnail: meta.og_image,
        duration_secs: None,
        formats: vec![],
        download: DownloadCapability::Unsupported,
        playback: PlaybackCapability::None,
        restriction_reason: Some(
            "This link is a web page, not a media file. Open it in the Browser tab and look for a direct file link.".into(),
        ),
        file_name: None,
    })
}

pub(crate) async fn fetch_page_meta(
    ctx: &ResolveContext,
    url: &Url,
) -> Result<html::PageMeta, PmhError> {
    let (resp, _) = get_following_redirects(&ctx.client, url, &HeaderMap::new(), &ctx.net).await?;
    if !resp.status().is_success() {
        return Err(status_to_error(resp.status(), resp.headers()));
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(pmh_net::map_reqwest_err)?;
        let room = MAX_PAGE_BYTES - buf.len();
        buf.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if buf.len() >= MAX_PAGE_BYTES {
            break; // bounded memory: metadata lives in <head>
        }
    }
    if buf.is_empty() {
        return Err(PmhError::new(ErrorKind::InvalidMedia, "The page was empty"));
    }
    Ok(html::parse(&String::from_utf8_lossy(&buf)))
}

fn human_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}
