//! URL detection, link cards and plain-text linkification.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use cpui::{Color, Ui};

use super::PreviewAction;
use crate::i18n::Lang;
use crate::theme::Palette;

pub use restsend_sdk::models::LinkPreview;

pub mod card;

const MAX_URL_LENGTH: usize = 2048;
const MAX_URLS_PER_TEXT: usize = 64;
const MAX_PREVIEW_ENTRIES: usize = 256;
const MAX_TEXT_LINK_ENTRIES: usize = 256;

/// Bounded cache of URL scans for rendered text. Large chat histories repaint
/// visible rows frequently; re-scanning/parsing long messages every frame is
/// wasteful and makes the timeline stutter.
#[derive(Default)]
pub struct TextLinkCache {
    entries: HashMap<u64, (String, Vec<UrlMatch>)>,
}

impl TextLinkCache {
    pub fn urls(&mut self, text: &str) -> &[UrlMatch] {
        if !text.contains("http://") && !text.contains("https://") {
            return &[];
        }
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let key = hasher.finish();
        let stale = match self.entries.get(&key) {
            Some((cached, _)) => cached != text,
            None => true,
        };
        if stale {
            if self.entries.len() >= MAX_TEXT_LINK_ENTRIES && !self.entries.contains_key(&key) {
                self.entries.clear();
            }
            let parsed = find_urls(text);
            self.entries.insert(key, (text.to_string(), parsed));
        }
        self.entries
            .get(&key)
            .map(|(_, matches)| matches.as_slice())
            .unwrap_or(&[])
    }

    pub fn first_url(&mut self, text: &str) -> Option<String> {
        self.urls(text).first().map(|found| found.url.clone())
    }
}

#[derive(Clone, Debug)]
pub enum LinkPreviewState {
    Loading,
    Ready(LinkPreview),
    Failed,
}

#[derive(Default)]
pub struct LinkState {
    previews: HashMap<String, LinkPreviewState>,
    requested: HashSet<String>,
}

impl LinkState {
    pub fn preview(&self, url: &str) -> Option<&LinkPreviewState> {
        self.previews.get(url)
    }

    pub fn mark_loading(&mut self, url: &str) -> bool {
        let key = url.to_string();
        if self.requested.contains(&key) || self.previews.contains_key(&key) {
            return false;
        }
        if self.previews.len() >= MAX_PREVIEW_ENTRIES {
            let evict = self.previews.iter().find_map(|(key, state)| {
                matches!(state, LinkPreviewState::Failed).then(|| key.clone())
            });
            match evict {
                Some(key) => {
                    self.previews.remove(&key);
                }
                None => return false,
            }
        }
        self.requested.insert(key.clone());
        self.previews.insert(key, LinkPreviewState::Loading);
        true
    }

    pub fn finish(&mut self, url: &str, result: Result<LinkPreview, String>) {
        let key = url.to_string();
        self.requested.remove(&key);
        match result {
            Ok(preview) => {
                self.previews.insert(key, LinkPreviewState::Ready(preview));
            }
            Err(_) => {
                self.previews.insert(key, LinkPreviewState::Failed);
            }
        }
    }

    #[cfg(test)]
    pub fn reset_retry(&mut self, url: &str) {
        self.requested.remove(url);
        self.previews.remove(url);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlMatch {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

/// Finds absolute `http(s)` URLs in plain text, trimming common trailing
/// punctuation and validating them with the URL parser.
pub fn find_urls(text: &str) -> Vec<UrlMatch> {
    let bytes = text.as_bytes();
    let mut results = Vec::new();
    let mut i = 0;
    while i < bytes.len() && results.len() < MAX_URLS_PER_TEXT {
        let rest = &text[i..];
        let scheme_len = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            0
        };
        if scheme_len == 0 {
            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            continue;
        }
        // Do not match inside a word like "xhttp://".
        if i > 0 {
            let prev = text[..i].chars().next_back().unwrap_or(' ');
            if prev.is_ascii_alphanumeric() || prev == '_' {
                i += scheme_len;
                continue;
            }
        }
        let mut end = i + scheme_len;
        for (offset, ch) in text[i + scheme_len..].char_indices() {
            let at = i + scheme_len + offset;
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '<' | '>' | '"' | '\'' | '`' | '，' | '。' | '；' | '！' | '？'
                )
            {
                end = at;
                break;
            }
            end = at + ch.len_utf8();
        }
        if end.saturating_sub(i) > MAX_URL_LENGTH + 128 {
            i = end;
            continue;
        }
        // Trim sentence punctuation and unbalanced closing parentheses.
        while end > i {
            let last = text[..end].chars().next_back().unwrap_or(' ');
            let trim = matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}')
                || matches!(last, '。' | '，' | '；' | '：' | '！' | '？' | '）' | '】');
            if trim {
                let candidate = &text[i..end];
                if last == ')' && candidate.matches('(').count() >= candidate.matches(')').count() {
                    break;
                }
                if last == ']' && candidate.matches('[').count() >= candidate.matches(']').count() {
                    break;
                }
                if last == '}' && candidate.matches('{').count() >= candidate.matches('}').count() {
                    break;
                }
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if end <= i + scheme_len {
            i += scheme_len;
            continue;
        }
        let candidate = &text[i..end];
        if candidate.len() > MAX_URL_LENGTH {
            i = end;
            continue;
        }
        if let Ok(parsed) = reqwest::Url::parse(candidate) {
            if parsed.scheme() == "http" || parsed.scheme() == "https" {
                if parsed.host_str().is_some() {
                    results.push(UrlMatch {
                        start: i,
                        end,
                        url: candidate.to_string(),
                    });
                    i = end;
                    continue;
                }
            }
        }
        i += scheme_len;
    }
    results
}

#[cfg(test)]
pub fn extract_unique_urls(text: &str, max: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for found in find_urls(text) {
        if seen.insert(found.url.clone()) {
            out.push(found.url);
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

/// First URL in a message, used to pick one link card per message.
#[allow(dead_code)]
pub fn first_url(text: &str) -> Option<String> {
    find_urls(text).into_iter().next().map(|found| found.url)
}

/// Renders plain text with clickable http(s) URLs.
pub fn render_linkified_text(
    ui: &mut Ui<'_>,
    text: &str,
    size: f32,
    color: Color,
    _p: &Palette,
    links: &mut TextLinkCache,
    actions: &mut Vec<PreviewAction>,
) {
    let matches = links.urls(text);
    if matches.is_empty() {
        ui.text(text).text_size(size).text_color(color).selectable();
        return;
    }
    let clicked = ui
        .rich_text::<usize>(|t| {
            let mut cursor = 0;
            for (index, found) in matches.iter().enumerate() {
                if found.start > cursor {
                    t.text(&text[cursor..found.start]);
                }
                t.link(found.url.as_str(), index);
                cursor = found.end;
            }
            if cursor < text.len() {
                t.text(&text[cursor..]);
            }
        })
        .text_size(size)
        .text_color(color)
        .w_fill()
        .selectable()
        .clicked_key();
    if let Some(index) = clicked {
        if let Some(found) = matches.get(index) {
            if found.url.starts_with("https://") || found.url.starts_with("http://") {
                actions.push(PreviewAction::OpenUrl(found.url.clone()));
            }
        }
    }
}

#[allow(dead_code)]
pub fn card_url_for_message(message: &crate::model::Message) -> Option<String> {
    let mut cache = TextLinkCache::default();
    card_url_for_message_cached(&mut cache, message)
}

/// First URL in a message, reusing the rendered-text URL scan cache.
pub fn card_url_for_message_cached(
    links: &mut TextLinkCache,
    message: &crate::model::Message,
) -> Option<String> {
    use crate::model::MessageKind;
    match &message.kind {
        MessageKind::Text { text } | MessageKind::Markdown { text } => {
            links.first_url(&text.zh).or_else(|| links.first_url(&text.en))
        }
        MessageKind::BotCard(card) => {
            if let Some(url) = links.first_url(&card.markdown.zh) {
                return Some(url);
            }
            if let Some(url) = links.first_url(&card.markdown.en) {
                return Some(url);
            }
            for field in &card.fields {
                if let Some(url) = links.first_url(&field.value.zh) {
                    return Some(url);
                }
            }
            None
        }
        _ => None,
    }
}

pub fn render_card_for_url(
    ui: &mut Ui<'_>,
    state: &LinkState,
    url: &str,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<PreviewAction>,
) {
    let Some(link_state) = state.preview(url) else {
        return;
    };
    match link_state {
        LinkPreviewState::Loading => {}
        LinkPreviewState::Failed => {}
        LinkPreviewState::Ready(preview) => {
            card::render_link_card(ui, preview, p, lang, actions);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_http_urls_and_trims_punctuation() {
        let found = find_urls("See https://example.com/a?b=1, and http://test.local/x.");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].url, "https://example.com/a?b=1");
        assert_eq!(found[1].url, "http://test.local/x");
    }

    #[test]
    fn keeps_balanced_parentheses_in_url() {
        let found = find_urls("(https://en.wikipedia.org/wiki/Rust_(programming_language))");
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].url,
            "https://en.wikipedia.org/wiki/Rust_(programming_language)"
        );
    }

    #[test]
    fn ignores_non_http_and_words() {
        assert!(find_urls("ftp://example.com xhttp://example.com").is_empty());
    }

    #[test]
    fn deduplicates_urls_and_limits() {
        let urls = extract_unique_urls(
            "https://a.example https://a.example https://b.example https://c.example",
            2,
        );
        assert_eq!(urls, vec!["https://a.example", "https://b.example"]);
    }

    #[test]
    fn picks_one_url_per_message_for_cards() {
        use crate::model::{Message, MessageKind, Sender, L};

        let message = Message {
            id: "m1".into(),
            from: Sender::Them,
            sender: None,
            hue: crate::model::Hue::Ocean,
            time: "10:00".into(),
            kind: MessageKind::Text {
                text: L::same("Read https://example.com/a and https://example.com/b"),
            },
            reactions: Vec::new(),
            quote: None,
            status: None,
        };
        assert_eq!(
            card_url_for_message(&message).as_deref(),
            Some("https://example.com/a")
        );
        let markdown = Message {
            kind: MessageKind::Markdown {
                text: L::same("[docs](https://docs.rs/serde/latest)"),
            },
            ..message
        };
        assert_eq!(
            card_url_for_message(&markdown).as_deref(),
            Some("https://docs.rs/serde/latest")
        );
    }

    #[test]
    fn ignores_overlong_urls_and_caps_result_count() {
        let long = format!("https://example.com/{}", "a".repeat(4096));
        assert!(find_urls(&long).is_empty());
        let many = (0..200)
            .map(|i| format!("https://example.com/{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(find_urls(&many).len(), 64);
    }

    #[test]
    fn text_link_cache_reuses_results_and_stays_bounded() {
        let mut cache = TextLinkCache::default();
        let text = "Read https://example.com/a and https://example.com/b.";
        assert_eq!(cache.urls(text).len(), 2);
        assert_eq!(cache.first_url(text).as_deref(), Some("https://example.com/a"));
        assert!(cache.urls("no links at all here").is_empty());
        for i in 0..(MAX_TEXT_LINK_ENTRIES + 8) {
            let _ = cache.urls(&format!("https://example.com/{i}"));
        }
        assert!(cache.entries.len() <= MAX_TEXT_LINK_ENTRIES);
    }

    #[test]
    fn state_caps_entries_without_unbounded_growth() {
        let mut state = LinkState::default();
        for i in 0..300 {
            let _ = state.mark_loading(&format!("https://example.com/{i}"));
        }
        assert!(state.previews.len() <= 256);
        assert!(state.requested.len() <= 256);
    }

    #[test]
    fn state_tracks_loading_and_result() {
        let mut state = LinkState::default();
        assert!(state.mark_loading("https://example.com"));
        assert!(!state.mark_loading("https://example.com"));
        let preview = LinkPreview {
            url: "https://example.com".into(),
            title: "Example".into(),
            ..Default::default()
        };
        state.finish("https://example.com", Ok(preview));
        assert!(matches!(
            state.preview("https://example.com"),
            Some(LinkPreviewState::Ready(preview)) if preview.title == "Example"
        ));
        state.reset_retry("https://example.com");
        assert!(state.preview("https://example.com").is_none());
    }
}
