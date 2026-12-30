//! HTTP helpers: SSRF-safe client, redirect handling, header parsing.

use pmh_domain::url_policy::{host_literal_is_private, is_private_ip};
use pmh_domain::{ErrorKind, PmhError};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderMap, HeaderValue, LOCATION, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use std::net::SocketAddr;
use std::sync::Arc;
use url::Url;

/// Network policy shared by the downloader and the resolver.
#[derive(Debug, Clone)]
pub struct NetConfig {
    pub connect_timeout: std::time::Duration,
    /// Allow loopback/private-network targets.
    pub allow_private_hosts: bool,
    pub max_redirects: usize,
    pub user_agent: String,
}

/// DNS resolver that drops private/loopback results, so that a public host
/// name cannot be used to reach the local network (including DNS rebinding,
/// because the check happens on the addresses that are actually connected to).
struct SafeResolver;

impl Resolve for SafeResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| !is_private_ip(&a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(format!("host '{host}' resolves only to private addresses").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

pub fn build_client(cfg: &NetConfig) -> Result<Client, PmhError> {
    let mut b = Client::builder()
        .user_agent(cfg.user_agent.clone())
        .connect_timeout(cfg.connect_timeout)
        // Redirects are followed manually so each hop can be validated.
        .redirect(reqwest::redirect::Policy::none())
        .pool_idle_timeout(std::time::Duration::from_secs(30));
    if !cfg.allow_private_hosts {
        b = b.dns_resolver(Arc::new(SafeResolver));
    }
    b.build()
        .map_err(|e| PmhError::new(ErrorKind::Internal, format!("HTTP client init failed: {e}")))
}

/// Validate one hop of a request chain (scheme + literal host).
pub fn check_hop(url: &Url, allow_private: bool) -> Result<(), PmhError> {
    match url.scheme() {
        "http" | "https" => {}
        s => {
            return Err(PmhError::new(
                ErrorKind::UnsupportedSource,
                format!("Blocked redirect to unsupported scheme '{s}'"),
            ))
        }
    }
    if !allow_private && host_literal_is_private(url) {
        return Err(PmhError::new(
            ErrorKind::AccessDenied,
            "Blocked request to a local or private network address",
        ));
    }
    Ok(())
}

/// Send a GET and follow redirects manually (each hop validated).
/// Returns the final response and the final URL.
pub async fn get_following_redirects(
    client: &Client,
    start: &Url,
    headers: &HeaderMap,
    cfg: &NetConfig,
) -> Result<(Response, Url), PmhError> {
    let mut current = start.clone();
    for _ in 0..=cfg.max_redirects {
        check_hop(&current, cfg.allow_private_hosts)?;
        let resp = client
            .get(current.clone())
            .headers(headers.clone())
            .send()
            .await
            .map_err(map_reqwest_err)?;
        if resp.status().is_redirection() && resp.status() != StatusCode::NOT_MODIFIED {
            let loc = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    PmhError::new(ErrorKind::Server, "Redirect without a Location header")
                })?;
            current = current.join(loc).map_err(|_| {
                PmhError::new(ErrorKind::Server, "Redirect with an invalid Location")
            })?;
            if !current.username().is_empty() || current.password().is_some() {
                return Err(PmhError::new(
                    ErrorKind::UnsupportedSource,
                    "Redirect to a URL with embedded credentials was blocked",
                ));
            }
            continue;
        }
        return Ok((resp, current));
    }
    Err(PmhError::new(ErrorKind::Server, "Too many redirects"))
}

pub fn map_reqwest_err(e: reqwest::Error) -> PmhError {
    let msg = sanitize_error_text(&e.to_string());
    if e.is_timeout() {
        PmhError::new(ErrorKind::Network, format!("Connection timed out ({msg})"))
    } else if e.is_connect() {
        // A connect failure caused by our resolver filter is not retryable.
        if msg.contains("private addresses") {
            PmhError::new(
                ErrorKind::AccessDenied,
                "Blocked request to a local or private network address",
            )
        } else {
            PmhError::new(ErrorKind::Network, format!("Could not connect ({msg})"))
        }
    } else {
        PmhError::new(ErrorKind::Network, msg)
    }
}

/// Remove URL query strings from error text so tokens do not leak into logs/UI.
pub fn sanitize_error_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut skipping = false;
    for c in s.chars() {
        if skipping {
            if c.is_whitespace() || c == ')' || c == '"' || c == '\'' {
                skipping = false;
                out.push(c);
            }
            continue;
        }
        if c == '?' && out.contains("://") {
            skipping = true;
            out.push_str("?…");
            continue;
        }
        out.push(c);
    }
    out
}

pub fn status_to_error(status: StatusCode, headers: &HeaderMap) -> PmhError {
    let code = status.as_u16();
    match code {
        401 | 403 => PmhError::new(
            ErrorKind::AccessDenied,
            format!("Access denied by the server (HTTP {code})"),
        ),
        404 | 410 => PmhError::new(
            ErrorKind::NotFound,
            format!("The file was not found on the server (HTTP {code})"),
        ),
        429 => PmhError::new(
            ErrorKind::RateLimited,
            "The server is rate limiting requests (HTTP 429)",
        )
        .with_retry_after(parse_retry_after(headers)),
        500..=599 => PmhError::new(ErrorKind::Server, format!("Server error (HTTP {code})"))
            .with_retry_after(parse_retry_after(headers)),
        _ => PmhError::new(
            ErrorKind::UnsupportedSource,
            format!("Unexpected server response (HTTP {code})"),
        ),
    }
}

pub fn parse_retry_after(h: &HeaderMap) -> Option<u64> {
    h.get(RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
}

#[derive(Debug, PartialEq, Eq)]
pub struct ContentRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

/// Parse `bytes START-END/TOTAL` (TOTAL may be `*`).
pub fn parse_content_range(v: &str) -> Option<ContentRange> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (s, e) = range.trim().split_once('-')?;
    let start = s.trim().parse().ok()?;
    let end: u64 = e.trim().parse().ok()?;
    if end < start {
        return None;
    }
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    if let Some(t) = total {
        if end >= t {
            return None;
        }
    }
    Some(ContentRange { start, end, total })
}

pub fn header_str(h: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    h.get(name)?.to_str().ok().map(|s| s.trim().to_string())
}

pub fn hv(s: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parsing() {
        assert_eq!(
            parse_content_range("bytes 100-199/1000"),
            Some(ContentRange {
                start: 100,
                end: 199,
                total: Some(1000)
            })
        );
        assert_eq!(
            parse_content_range("bytes 0-9/*"),
            Some(ContentRange {
                start: 0,
                end: 9,
                total: None
            })
        );
        assert_eq!(parse_content_range("bytes 10-5/100"), None);
        assert_eq!(
            parse_content_range("bytes 0-100/100"),
            None,
            "end must be < total"
        );
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(parse_content_range("garbage"), None);
    }

    #[test]
    fn hop_validation() {
        let ok = Url::parse("https://example.com/x").unwrap();
        assert!(check_hop(&ok, false).is_ok());
        let local = Url::parse("http://127.0.0.1:8080/x").unwrap();
        assert_eq!(
            check_hop(&local, false).unwrap_err().kind,
            ErrorKind::AccessDenied
        );
        assert!(check_hop(&local, true).is_ok());
        let meta = Url::parse("http://169.254.169.254/latest").unwrap();
        assert!(check_hop(&meta, false).is_err());
        let ftp = Url::parse("ftp://example.com/x").unwrap();
        assert!(check_hop(&ftp, true).is_err());
    }

    #[test]
    fn error_text_hides_query_strings() {
        let s = sanitize_error_text(
            "error sending request for url (https://a.test/f?token=SECRET&x=1)",
        );
        assert!(!s.contains("SECRET"), "{s}");
    }

    #[test]
    fn status_mapping() {
        let h = HeaderMap::new();
        assert_eq!(
            status_to_error(StatusCode::FORBIDDEN, &h).kind,
            ErrorKind::AccessDenied
        );
        assert_eq!(
            status_to_error(StatusCode::NOT_FOUND, &h).kind,
            ErrorKind::NotFound
        );
        assert_eq!(
            status_to_error(StatusCode::TOO_MANY_REQUESTS, &h).kind,
            ErrorKind::RateLimited
        );
        assert_eq!(
            status_to_error(StatusCode::BAD_GATEWAY, &h).kind,
            ErrorKind::Server
        );
    }
}
