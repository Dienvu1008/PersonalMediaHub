use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use pmh_domain::media::*;
use pmh_domain::{ErrorKind, PmhError};
use pmh_net::{build_client, NetConfig};
use pmh_resolver::*;
use std::sync::Arc;
use url::Url;

fn net() -> NetConfig {
    NetConfig {
        connect_timeout: std::time::Duration::from_secs(5),
        allow_private_hosts: true,
        max_redirects: 5,
        user_agent: "pmh-test".into(),
    }
}

async fn ranged(
    h: HeaderMap,
    mime: &'static str,
    size: u64,
    extra: Option<(&'static str, &'static str)>,
) -> Response {
    let mut b = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ETAG, "\"v1\"")
        .header(header::ACCEPT_RANGES, "bytes");
    if let Some((k, v)) = extra {
        b = b.header(k, v);
    }
    if h.contains_key(header::RANGE) {
        b.status(206)
            .header(header::CONTENT_RANGE, format!("bytes 0-0/{size}"))
            .header(header::CONTENT_LENGTH, 1)
            .body(Body::from(vec![0u8]))
            .unwrap()
    } else {
        b.status(200)
            .header(header::CONTENT_LENGTH, size)
            .body(Body::from(vec![0u8; size as usize]))
            .unwrap()
    }
}

async fn server() -> String {
    let app = Router::new()
        .route("/song.mp3", get(|h: HeaderMap| ranged(h, "audio/mpeg", 5000, None)))
        .route("/clip", get(|h: HeaderMap| ranged(h, "video/mp4", 9000, Some(("content-disposition", "attachment; filename=\"../My Clip.mp4\"")))))
        .route(
            "/plain.bin",
            get(|| async {
                Response::builder().header(header::CONTENT_TYPE, "application/octet-stream").header(header::CONTENT_LENGTH, 300).body(Body::from(vec![1u8; 300])).unwrap()
            }),
        )
        .route(
            "/page",
            get(|| async {
                Response::builder()
                    .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .body(Body::from(r#"<html><head><title>Fallback</title><meta property="og:title" content="Great &amp; Song"><meta property="og:image" content="https://x.test/c.jpg"></head><body>hi</body></html>"#))
                    .unwrap()
            }),
        )
        .route("/forbidden", get(|| async { StatusCode::FORBIDDEN.into_response() }))
        .route("/go", get(|| async { Response::builder().status(302).header(header::LOCATION, "/song.mp3").body(Body::empty()).unwrap() }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    format!("http://{addr}")
}

fn resolver() -> Resolver {
    Resolver::with_defaults(build_client(&net()).unwrap(), net())
}

#[tokio::test]
async fn direct_audio_link_is_downloadable_with_size_and_resume() {
    let base = server().await;
    let c = resolver()
        .inspect(&format!("{base}/song.mp3"))
        .await
        .unwrap();
    assert_eq!(c.media_type, MediaType::Audio);
    assert_eq!(c.download, DownloadCapability::Direct);
    assert_eq!(c.playback, PlaybackCapability::LocalFile);
    assert_eq!(c.formats[0].size_bytes, Some(5000));
    assert_eq!(c.formats[0].supports_resume, Some(true));
    assert_eq!(c.file_name.as_deref(), Some("song.mp3"));
    assert_eq!(c.source_id, "generic_http");
}

#[tokio::test]
async fn content_disposition_name_is_sanitized() {
    let base = server().await;
    let c = resolver().inspect(&format!("{base}/clip")).await.unwrap();
    assert_eq!(c.file_name.as_deref(), Some("My Clip.mp4"));
    assert_eq!(c.media_type, MediaType::Video);
}

#[tokio::test]
async fn server_without_range_is_reported_as_not_resumable() {
    let base = server().await;
    let c = resolver()
        .inspect(&format!("{base}/plain.bin"))
        .await
        .unwrap();
    assert_eq!(c.formats[0].size_bytes, Some(300));
    assert_eq!(c.formats[0].supports_resume, Some(false));
    assert_eq!(c.media_type, MediaType::Other);
}

#[tokio::test]
async fn redirects_are_followed() {
    let base = server().await;
    let c = resolver().inspect(&format!("{base}/go")).await.unwrap();
    assert_eq!(c.formats[0].size_bytes, Some(5000));
}

#[tokio::test]
async fn html_page_is_not_offered_as_a_download() {
    let base = server().await;
    let c = resolver().inspect(&format!("{base}/page")).await.unwrap();
    assert_eq!(c.media_type, MediaType::Page);
    assert_eq!(c.download, DownloadCapability::Unsupported);
    assert_eq!(c.title, "Great & Song");
    assert_eq!(c.thumbnail.as_deref(), Some("https://x.test/c.jpg"));
    assert!(c.restriction_reason.unwrap().contains("web page"));
    assert!(c.formats.is_empty());
}

#[tokio::test]
async fn access_denied_is_an_error_not_a_candidate() {
    let base = server().await;
    let e = resolver()
        .inspect(&format!("{base}/forbidden"))
        .await
        .unwrap_err();
    assert_eq!(e.kind, ErrorKind::AccessDenied);
}

#[tokio::test]
async fn invalid_and_private_urls_are_rejected() {
    let r = Resolver::with_defaults(
        build_client(&NetConfig {
            allow_private_hosts: false,
            ..net()
        })
        .unwrap(),
        NetConfig {
            allow_private_hosts: false,
            ..net()
        },
    );
    assert!(r.inspect("ftp://example.com/a").await.is_err());
    assert_eq!(
        r.inspect("http://127.0.0.1:1/a").await.unwrap_err().kind,
        ErrorKind::AccessDenied
    );
}

struct AlwaysFails;

#[async_trait]
impl SourceAdapter for AlwaysFails {
    fn id(&self) -> &'static str {
        "broken"
    }
    fn name(&self) -> &'static str {
        "Broken"
    }
    fn can_handle(&self, _: &Url) -> bool {
        true
    }
    async fn inspect(&self, _: &ResolveContext, _: &Url) -> Result<MediaCandidate, PmhError> {
        Err(PmhError::new(
            ErrorKind::Internal,
            "site changed its layout",
        ))
    }
}

#[tokio::test]
async fn failing_site_adapter_falls_back_to_generic_http() {
    let base = server().await;
    let r = Resolver::empty(build_client(&net()).unwrap(), net());
    r.register(Arc::new(AlwaysFails));
    r.register(Arc::new(GenericHttpAdapter));
    let c = r.inspect(&format!("{base}/song.mp3")).await.unwrap();
    assert_eq!(c.source_id, "generic_http");
}

#[tokio::test]
async fn adapters_can_be_disabled_independently() {
    let base = server().await;
    let r = Resolver::empty(build_client(&net()).unwrap(), net());
    r.register(Arc::new(AlwaysFails));
    r.register(Arc::new(GenericHttpAdapter));
    r.set_enabled("generic_http", false);
    let e = r.inspect(&format!("{base}/song.mp3")).await.unwrap_err();
    assert_eq!(
        e.kind,
        ErrorKind::Internal,
        "only the broken adapter was left"
    );
    r.set_enabled("generic_http", true);
    assert!(r.inspect(&format!("{base}/song.mp3")).await.is_ok());
    let infos = r.adapters();
    assert_eq!(infos.len(), 2);
    assert!(infos.iter().all(|i| i.enabled));
}

#[tokio::test]
async fn restricted_site_reports_playback_without_download() {
    let base = server().await;
    let rule = SiteRule {
        id: "testsite",
        name: "Test site",
        hosts: &["127.0.0.1"],
        playback: PlaybackCapability::EmbeddedOfficial,
        reason: "Not allowed.",
        oembed: None,
    };
    let r = Resolver::empty(build_client(&net()).unwrap(), net());
    r.register(Arc::new(RestrictedSiteAdapter::new(rule)));
    r.register(Arc::new(GenericHttpAdapter));
    let c = r.inspect(&format!("{base}/page")).await.unwrap();
    assert_eq!(c.source_id, "testsite");
    assert_eq!(c.download, DownloadCapability::Unsupported);
    assert_eq!(c.playback, PlaybackCapability::EmbeddedOfficial);
    assert!(c.formats.is_empty());
    assert_eq!(
        c.title, "Great & Song",
        "public page metadata is still shown"
    );
    assert_eq!(c.restriction_reason.as_deref(), Some("Not allowed."));
}

#[tokio::test]
async fn built_in_rules_never_offer_downloads() {
    let rules = pmh_resolver::default_site_rules();
    assert!(rules.iter().any(|r| r.id == "youtube"));
    assert!(rules.iter().any(|r| r.id == "zingmp3"));
    assert!(rules.iter().any(|r| r.id == "nhaccuatui"));
    assert!(rules.iter().all(|r| !r.reason.is_empty()));
}
