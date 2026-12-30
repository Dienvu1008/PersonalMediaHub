//! Sites that PMH recognises but for which no permitted download mechanism exists.
//!
//! Investigation summary (see docs/adr/0005-site-adapters.md):
//! - YouTube: Terms of Service forbid downloading outside YouTube's own features. PMH offers
//!   official oEmbed metadata and the official embedded player only.
//! - Zing MP3 and NhacCuaTui: stream behind signed, session-bound endpoints and offer no public
//!   download interface for third-party apps. PMH reads the public page title and image only.
//!
//! These adapters never produce a download format. They exist so the user gets an accurate
//! explanation instead of a failed transfer or a saved HTML page.

use crate::generic::fetch_page_meta;
use crate::{ResolveContext, SourceAdapter};
use async_trait::async_trait;
use pmh_domain::media::*;
use pmh_domain::PmhError;
use pmh_net::{get_following_redirects, status_to_error};
use reqwest::header::HeaderMap;
use url::Url;

#[derive(Clone)]
pub struct SiteRule {
    pub id: &'static str,
    pub name: &'static str,
    /// Host suffixes, e.g. `youtube.com` also matches `www.youtube.com`.
    pub hosts: &'static [&'static str],
    pub playback: PlaybackCapability,
    pub reason: &'static str,
    /// Official oEmbed endpoint (metadata only), if the provider has one.
    pub oembed: Option<&'static str>,
}

pub fn default_rules() -> Vec<SiteRule> {
    vec![
        SiteRule {
            id: "youtube",
            name: "YouTube",
            hosts: &["youtube.com", "youtu.be", "youtube-nocookie.com"],
            playback: PlaybackCapability::EmbeddedOfficial,
            reason: "YouTube does not permit downloads outside its own apps. PMH shows the video's details and plays it in YouTube's official embedded player.",
            oembed: Some("https://www.youtube.com/oembed"),
        },
        SiteRule {
            id: "zingmp3",
            name: "Zing MP3",
            hosts: &["zingmp3.vn"],
            playback: PlaybackCapability::None,
            reason: "Zing MP3 offers no download option for other apps, so PMH cannot download from it. Use the Zing MP3 app or website to listen.",
            oembed: None,
        },
        SiteRule {
            id: "nhaccuatui",
            name: "NhacCuaTui",
            hosts: &["nhaccuatui.com"],
            playback: PlaybackCapability::None,
            reason: "NhacCuaTui offers no download option for other apps, so PMH cannot download from it. Use the NhacCuaTui app or website to listen.",
            oembed: None,
        },
    ]
}

pub struct RestrictedSiteAdapter {
    rule: SiteRule,
}

impl RestrictedSiteAdapter {
    pub fn new(rule: SiteRule) -> Self {
        Self { rule }
    }
}

#[async_trait]
impl SourceAdapter for RestrictedSiteAdapter {
    fn id(&self) -> &'static str {
        self.rule.id
    }

    fn name(&self) -> &'static str {
        self.rule.name
    }

    fn can_handle(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.to_ascii_lowercase();
        self.rule
            .hosts
            .iter()
            .any(|h| host == *h || host.ends_with(&format!(".{h}")))
    }

    async fn inspect(&self, ctx: &ResolveContext, url: &Url) -> Result<MediaCandidate, PmhError> {
        let mut title = None;
        let mut thumbnail = None;

        if let Some(endpoint) = self.rule.oembed {
            if let Ok(mut ep) = Url::parse(endpoint) {
                ep.query_pairs_mut()
                    .append_pair("url", url.as_str())
                    .append_pair("format", "json");
                if let Ok((resp, _)) =
                    get_following_redirects(&ctx.client, &ep, &HeaderMap::new(), &ctx.net).await
                {
                    if resp.status().is_success() {
                        if let Ok(text) = resp.text().await {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                                title = v.get("title").and_then(|t| t.as_str()).map(str::to_string);
                                thumbnail = v
                                    .get("thumbnail_url")
                                    .and_then(|t| t.as_str())
                                    .map(str::to_string);
                            }
                        }
                    } else {
                        let _ = status_to_error(resp.status(), resp.headers());
                    }
                }
            }
        }
        if title.is_none() {
            // Public page metadata only; failure here must not hide the explanation.
            if let Ok(meta) = fetch_page_meta(ctx, url).await {
                title = meta.og_title.or(meta.title);
                thumbnail = thumbnail.or(meta.og_image);
            }
        }

        Ok(MediaCandidate {
            id: format!("{}:{}", self.rule.id, url),
            source_id: self.rule.id.into(),
            source_url: url.to_string(),
            title: title.unwrap_or_else(|| format!("{} link", self.rule.name)),
            media_type: MediaType::Page,
            thumbnail,
            duration_secs: None,
            formats: vec![],
            download: DownloadCapability::Unsupported,
            playback: self.rule.playback,
            restriction_reason: Some(self.rule.reason.into()),
            file_name: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(id: &str) -> RestrictedSiteAdapter {
        RestrictedSiteAdapter::new(default_rules().into_iter().find(|r| r.id == id).unwrap())
    }

    #[test]
    fn host_matching_is_suffix_based_and_strict() {
        let yt = adapter("youtube");
        for ok in [
            "https://www.youtube.com/watch?v=1",
            "https://youtu.be/abc",
            "https://m.youtube.com/x",
        ] {
            assert!(yt.can_handle(&Url::parse(ok).unwrap()), "{ok}");
        }
        for no in [
            "https://notyoutube.com/x",
            "https://youtube.com.evil.test/x",
            "https://example.com/youtube.com",
        ] {
            assert!(!yt.can_handle(&Url::parse(no).unwrap()), "{no}");
        }
        assert!(adapter("zingmp3")
            .can_handle(&Url::parse("https://zingmp3.vn/bai-hat/x/ZW.html").unwrap()));
        assert!(adapter("nhaccuatui")
            .can_handle(&Url::parse("https://www.nhaccuatui.com/bai-hat/x.html").unwrap()));
    }
}
