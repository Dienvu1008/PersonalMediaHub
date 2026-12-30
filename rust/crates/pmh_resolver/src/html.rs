//! Minimal HTML metadata extraction (title and Open Graph tags). Input is untrusted.

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PageMeta {
    pub title: Option<String>,
    pub og_title: Option<String>,
    pub og_image: Option<String>,
    pub og_type: Option<String>,
    pub oembed_title: Option<String>,
}

pub fn parse(html: &str) -> PageMeta {
    let mut meta = PageMeta::default();
    let lower = html.to_ascii_lowercase();

    if let Some(s) = lower.find("<title") {
        if let Some(gt) = lower[s..].find('>') {
            let start = s + gt + 1;
            if let Some(end) = lower[start..].find("</title") {
                let t = decode_entities(html[start..start + end].trim());
                if !t.is_empty() {
                    meta.title = Some(collapse_ws(&t));
                }
            }
        }
    }

    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<meta") {
        let start = pos + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let tag = &html[start..start + end_rel];
        pos = start + end_rel + 1;
        let key = attr(tag, "property").or_else(|| attr(tag, "name"));
        let content = attr(tag, "content");
        if let (Some(k), Some(c)) = (key, content) {
            let c = decode_entities(&c);
            match k.to_ascii_lowercase().as_str() {
                "og:title" => meta.og_title.get_or_insert(c),
                "og:image" => meta.og_image.get_or_insert(c),
                "og:type" => meta.og_type.get_or_insert(c),
                _ => continue,
            };
        }
    }
    meta
}

/// Reads `name="value"` / `name='value'` from a tag, case-insensitively on the name.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(i) = lower[search..].find(name) {
        let at = search + i;
        search = at + name.len();
        let before_ok = at == 0
            || !lower.as_bytes()[at - 1].is_ascii_alphanumeric()
                && lower.as_bytes()[at - 1] != b'-';
        if !before_ok {
            continue;
        }
        let rest = tag[at + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let q = rest.chars().next()?;
        if q == '"' || q == '\'' {
            let inner = &rest[1..];
            let end = inner.find(q)?;
            return Some(inner[..end].to_string());
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        return Some(rest[..end].to_string());
    }
    None
}

fn decode_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_title_and_og() {
        let m = parse(
            r#"<html><head><TITLE> A &amp; B
            song </title>
            <meta property="og:title" content="Song &quot;Name&quot;">
            <meta content='https://x.test/i.jpg' property='og:image'/>
            <meta name="description" content="ignored"></head>"#,
        );
        assert_eq!(m.title.as_deref(), Some("A & B song"));
        assert_eq!(m.og_title.as_deref(), Some("Song \"Name\""));
        assert_eq!(m.og_image.as_deref(), Some("https://x.test/i.jpg"));
    }

    #[test]
    fn tolerates_garbage() {
        assert_eq!(parse("<<<meta <title"), PageMeta::default());
        assert_eq!(parse(""), PageMeta::default());
    }
}
