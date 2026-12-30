//! URL validation for untrusted input (spec section 16).

use crate::error::{ErrorKind, PmhError};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

/// Parse and validate a user-supplied URL. Only http/https with a host and no
/// embedded credentials are accepted.
pub fn parse_download_url(raw: &str) -> Result<Url, PmhError> {
    let raw = raw.trim();
    let url = Url::parse(raw)
        .map_err(|e| PmhError::new(ErrorKind::UnsupportedSource, format!("Invalid URL: {e}")))?;
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(PmhError::new(
                ErrorKind::UnsupportedSource,
                format!("Unsupported URL scheme '{other}'. Only http and https are supported."),
            ))
        }
    }
    if url.host_str().is_none() {
        return Err(PmhError::new(
            ErrorKind::UnsupportedSource,
            "URL has no host",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(PmhError::new(
            ErrorKind::UnsupportedSource,
            "URLs with embedded credentials are not supported",
        ));
    }
    Ok(url)
}

pub fn is_private_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn is_private_v4(ip: &Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT
}

fn is_private_v6(ip: &Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(&v4);
    }
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // unique local
        || (seg[0] & 0xffc0) == 0xfe80 // link local
}

/// Cheap check on host literals; DNS results must be checked separately.
pub fn host_literal_is_private(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => is_private_v4(&ip),
        Some(Host::Ipv6(ip)) => is_private_v6(&ip),
        Some(Host::Domain(d)) => {
            let d = d.to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local")
        }
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_http_and_https_only() {
        assert!(parse_download_url("https://example.com/a.mp3").is_ok());
        assert!(parse_download_url("  http://example.com/a.mp3 ").is_ok());
        assert!(parse_download_url("ftp://example.com/a").is_err());
        assert!(parse_download_url("file:///c:/windows/win.ini").is_err());
        assert!(parse_download_url("javascript:alert(1)").is_err());
        assert!(parse_download_url("not a url").is_err());
        assert!(parse_download_url("https://user:pw@example.com/").is_err());
    }

    #[test]
    fn detects_private_hosts() {
        for u in [
            "http://127.0.0.1/",
            "http://10.1.2.3/",
            "http://192.168.0.1/",
            "http://169.254.169.254/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://localhost/",
            "http://printer.local/",
        ] {
            assert!(host_literal_is_private(&Url::parse(u).unwrap()), "{u}");
        }
        for u in [
            "http://8.8.8.8/",
            "https://example.com/",
            "http://[2001:db8::1]/",
        ] {
            assert!(!host_literal_is_private(&Url::parse(u).unwrap()), "{u}");
        }
    }
}
