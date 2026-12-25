use std::collections::HashMap;

use reqwest::Url;

const MAX_TITLE_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 400;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: String,
    pub description: String,
    pub site_name: String,
    pub image: Option<String>,
    pub favicon: Option<String>,
}

pub fn parse_metadata(html: &str, base: &Url) -> Metadata {
    let mut meta: HashMap<String, String> = HashMap::new();
    let mut favicon: Option<String> = None;
    let mut canonical: Option<String> = None;
    let mut title_tag: Option<String> = None;

    let lower = html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel_start) = lower[cursor..].find('<') {
        let start = cursor + rel_start;
        if lower[start..].starts_with("<!--") {
            if let Some(end) = lower[start + 4..].find("-->") {
                cursor = start + 4 + end + 3;
                continue;
            }
            break;
        }
        let Some(rel_end) = lower[start..].find('>') else {
            break;
        };
        let end = start + rel_end;
        let raw_tag = &html[start + 1..end];
        let tag_trimmed = raw_tag.trim_start();
        let tag_lower = tag_trimmed.to_ascii_lowercase();
        if tag_lower.starts_with("meta") {
            let attrs = parse_attributes(tag_trimmed);
            let key = attrs
                .get("property")
                .or_else(|| attrs.get("name"))
                .or_else(|| attrs.get("itemprop"))
                .cloned()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if let Some(content) = attrs.get("content") {
                let clean = clean_text(content);
                if !clean.is_empty() {
                    meta.entry(key).or_insert(clean);
                }
            }
        } else if tag_lower.starts_with("link") {
            let attrs = parse_attributes(tag_trimmed);
            let rel = attrs
                .get("rel")
                .map(|v| v.to_ascii_lowercase())
                .unwrap_or_default();
            if let Some(href) = attrs.get("href") {
                if rel.split_whitespace().any(|part| part == "icon") && favicon.is_none() {
                    favicon = resolve_url(base, href);
                } else if rel.split_whitespace().any(|part| part == "canonical") {
                    canonical = resolve_url(base, href);
                } else if rel == "image_src" && !meta.contains_key("og:image") {
                    if let Some(url) = resolve_url(base, href) {
                        meta.insert("og:image".into(), url);
                    }
                }
            }
        } else if tag_lower.starts_with("title") && !tag_lower.starts_with("title/") {
            if let Some(close) = lower[end + 1..].find("</title>") {
                let text = decode_entities(&html[end + 1..end + 1 + close]);
                let clean = clean_text(&text);
                if !clean.is_empty() {
                    title_tag = Some(clean);
                }
                cursor = end + 1 + close + "</title>".len();
                continue;
            }
        }
        cursor = end + 1;
    }

    let title = first_non_empty([
        meta.get("og:title"),
        meta.get("twitter:title"),
        title_tag.as_ref(),
        meta.get("name"),
    ]);
    let description = first_non_empty([
        meta.get("og:description"),
        meta.get("twitter:description"),
        meta.get("description"),
    ]);
    let site_name = first_non_empty([
        meta.get("og:site_name"),
        meta.get("application-name"),
        meta.get("twitter:site"),
    ]);
    let image = meta
        .get("og:image")
        .or_else(|| meta.get("twitter:image"))
        .or_else(|| meta.get("twitter:image:src"))
        .and_then(|raw| resolve_url(base, raw));
    let favicon = favicon.or_else(|| {
        let mut origin = base.clone();
        origin.set_path("/favicon.ico");
        origin.set_query(None);
        origin.set_fragment(None);
        Some(origin.to_string())
    });
    let final_title = truncate_chars(&title, MAX_TITLE_CHARS);
    let final_description = truncate_chars(&description, MAX_DESCRIPTION_CHARS);
    let final_site = if site_name.trim().is_empty() {
        canonical
            .as_deref()
            .and_then(|s| Url::parse(s).ok())
            .and_then(|u| {
                u.host_str()
                    .map(|h| h.trim_start_matches("www.").to_string())
            })
            .unwrap_or_default()
    } else {
        truncate_chars(&site_name, 120)
    };
    Metadata {
        title: final_title,
        description: final_description,
        site_name: clean_text(&final_site),
        image,
        favicon,
    }
}

fn first_non_empty<'a>(values: impl IntoIterator<Item = Option<&'a String>>) -> String {
    values
        .into_iter()
        .flatten()
        .map(|value| clean_text(value))
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn resolve_url(base: &Url, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let joined = base.join(raw).ok()?;
    if joined.scheme() != "http" && joined.scheme() != "https" {
        return None;
    }
    Some(joined.to_string())
}

fn parse_attributes(tag: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let bytes = tag.as_bytes();
    let mut i = 0usize;
    // Skip the tag name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            attrs.insert(name, String::new());
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let value = &tag[start..i.min(tag.len())];
            if i < bytes.len() {
                i += 1;
            }
            value.to_string()
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tag[start..i].to_string()
        };
        attrs.insert(name, decode_entities(&value));
    }
    attrs
}

fn clean_text(text: &str) -> String {
    let decoded = decode_entities(text);
    let mut out = String::with_capacity(decoded.len());
    let mut last_space = false;
    for ch in decoded.chars() {
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if let Some(semi) = rest[..rest.len().min(12)].find(';') {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_graph_twitter_and_fallback() {
        let base = Url::parse("https://example.com/articles/1").unwrap();
        let html = r#"
            <html><head>
            <title>Fallback title</title>
            <meta property="og:title" content="OG Title &amp; More">
            <meta name="description" content="A description">
            <meta property="og:description" content="OG description">
            <meta property="og:site_name" content="Example Site">
            <meta property="og:image" content="/images/cover.png">
            <link rel="shortcut icon" href="/favicon-32.png">
            </head><body></body></html>
        "#;
        let meta = parse_metadata(html, &base);
        assert_eq!(meta.title, "OG Title & More");
        assert_eq!(meta.description, "OG description");
        assert_eq!(meta.site_name, "Example Site");
        assert_eq!(
            meta.image.as_deref(),
            Some("https://example.com/images/cover.png")
        );
        assert_eq!(
            meta.favicon.as_deref(),
            Some("https://example.com/favicon-32.png")
        );
    }

    #[test]
    fn parses_title_and_single_quoted_meta() {
        let base = Url::parse("https://example.org/a/b").unwrap();
        let html =
            "<title>  Hello\n  World  </title>\n<meta name='description' content='single quoted'>";
        let meta = parse_metadata(html, &base);
        assert_eq!(meta.title, "Hello World");
        assert_eq!(meta.description, "single quoted");
    }

    #[test]
    fn handles_entities_and_truncation() {
        let base = Url::parse("https://example.com").unwrap();
        let long = "x".repeat(500);
        let html = format!(
            "<meta property=\"og:title\" content=\"A &lt; B &amp; C &quot;q&quot;\"><meta property=\"og:description\" content=\"{long}\">"
        );
        let meta = parse_metadata(&html, &base);
        assert_eq!(meta.title, "A < B & C \"q\"");
        assert_eq!(meta.description.chars().count(), MAX_DESCRIPTION_CHARS);
        assert!(meta.description.ends_with('…'));
    }

    #[test]
    fn preserves_emoji_and_unicode_metadata() {
        let base = Url::parse("https://example.com").unwrap();
        let html = "<meta property=\"og:title\" content=\"链接预览 🚀 中文 日本語 한국어\"><meta property=\"og:description\" content=\"OpenGraph ✨ Unicode café naïve\">";
        let meta = parse_metadata(html, &base);
        assert_eq!(meta.title, "链接预览 🚀 中文 日本語 한국어");
        assert_eq!(meta.description, "OpenGraph ✨ Unicode café naïve");
    }

    #[test]
    fn rejects_non_http_asset_urls() {
        let base = Url::parse("https://example.com").unwrap();
        let html = "<meta property=\"og:image\" content=\"javascript:alert(1)\"><link rel=\"icon\" href=\"data:image/png;base64,xx\">";
        let meta = parse_metadata(html, &base);
        assert!(meta.image.is_none());
        assert_eq!(
            meta.favicon.as_deref(),
            Some("https://example.com/favicon.ico")
        );
    }
}
