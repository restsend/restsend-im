//! Derived, revision-cached views over the active account's conversations.
//!
//! Filtering/searching/summarising every conversation on every repaint is
//! expensive once a user has many chats or long message histories. The UI
//! calls [`refresh_chat_view`] at most once per state change; per-frame reads
//! then use these cached slices/values.

use std::collections::{BTreeMap, HashMap};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChatViewKey {
    account_id: String,
    revision: u64,
    filter: Filter,
    kind_filter: Option<ChatKind>,
    tag_filter: Option<String>,
    search: String,
    chats_len: usize,
    active_chat: Option<String>,
    lang: Lang,
}

#[derive(Default)]
pub(super) struct ChatViewSnapshot {
    key: Option<ChatViewKey>,
    pub(super) indices: Vec<usize>,
    pub(super) search_hits: HashMap<usize, String>,
    pub(super) pending_counts: Vec<u32>,
    pub(super) total: u32,
    pub(super) unread_total: u32,
    pub(super) pending_total: u32,
    pub(super) direct_count: u32,
    pub(super) group_count: u32,
    pub(super) agent_count: u32,
    pub(super) tag_summaries: Vec<(L, u32)>,
    pub(super) active_pending: u32,
    pub(super) active_approval_state: Option<ApprovalState>,
    pub(super) active_message_index: HashMap<String, usize>,
    pub(super) account_unread: Vec<u32>,
    pub(super) account_pending: Vec<u32>,
}

impl ChatViewSnapshot {
    fn clear(&mut self) {
        self.key = None;
        self.indices.clear();
        self.search_hits.clear();
        self.pending_counts.clear();
        self.total = 0;
        self.unread_total = 0;
        self.pending_total = 0;
        self.direct_count = 0;
        self.group_count = 0;
        self.agent_count = 0;
        self.tag_summaries.clear();
        self.active_pending = 0;
        self.active_approval_state = None;
        self.active_message_index.clear();
        self.account_unread.clear();
        self.account_pending.clear();
    }
}

fn chat_meta_matches(chat: &Chat, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let tag_zh = chat.tag.as_ref().map(|t| t.zh.as_str()).unwrap_or("");
    let tag_en = chat.tag.as_ref().map(|t| t.en.as_str()).unwrap_or("");
    let source_zh = source_display_label(&chat.source, Lang::Zh);
    let source_en = source_display_label(&chat.source, Lang::En);
    let haystack = format!(
        "{} {} {} {} {} {} {} {} {}",
        chat.display_name(Lang::Zh),
        chat.display_name(Lang::En),
        chat.preview.zh,
        chat.preview.en,
        tag_zh,
        tag_en,
        chat.source,
        source_zh,
        source_en
    )
    .to_lowercase();
    haystack.contains(query)
}

fn chat_message_matches(chat: &Chat, query: &str) -> bool {
    if query.is_empty() {
        return false;
    }
    chat.messages.iter().any(|message| {
        [Lang::Zh, Lang::En].iter().any(|lang| {
            message
                .plain_text(*lang)
                .is_some_and(|text| text.to_lowercase().contains(query))
        })
    })
}

fn chat_search_hit(chat: &Chat, query: &str, lang: Lang) -> Option<String> {
    if query.is_empty() {
        return None;
    }
    chat.messages.iter().find_map(|message| {
        let zh = message.plain_text(Lang::Zh)?;
        let en = message.plain_text(Lang::En)?;
        if zh.to_lowercase().contains(query) || en.to_lowercase().contains(query) {
            let text = if lang == Lang::Zh { zh } else { en };
            let mut hit = format!("{}: {}", message.sender_name(lang), text);
            // The list row truncates to one line anyway; keep cached search
            // hits bounded even if a single message is very long.
            if hit.chars().count() > 240 {
                hit = hit.chars().take(240).collect();
            }
            Some(hit)
        } else {
            None
        }
    })
}

pub(super) fn refresh_chat_view(cache: &mut ChatViewSnapshot, state: &AppState) {
    if state.accounts.is_empty() {
        cache.clear();
        return;
    }
    let account_index = state.active_account.min(state.accounts.len() - 1);
    let account = &state.accounts[account_index];
    let query = state.search.trim().to_lowercase();
    let key = ChatViewKey {
        account_id: account.id.clone(),
        revision: account.view_revision,
        filter: state.filter,
        kind_filter: state.kind_filter,
        tag_filter: state.tag_filter.clone(),
        search: query.clone(),
        chats_len: account.chats.len(),
        active_chat: account.active_chat.clone(),
        lang: state.lang,
    };
    if cache.key.as_ref() == Some(&key) {
        return;
    }

    let chats = &account.chats;
    let active_index = account
        .active_chat
        .as_deref()
        .and_then(|id| chats.iter().position(|c| c.id == id))
        .or_else(|| (!chats.is_empty()).then_some(0));

    let mut pending_counts = Vec::with_capacity(chats.len());
    let mut active_approval_state = None;
    let mut active_pending = 0u32;
    let mut active_message_index = HashMap::new();
    for (index, chat) in chats.iter().enumerate() {
        let mut pending = 0u32;
        let is_active = Some(index) == active_index;
        for (message_index, message) in chat.messages.iter().enumerate() {
            if is_active {
                active_message_index.insert(message.id.clone(), message_index);
            }
            if let MessageKind::Approval(card) = &message.kind {
                if is_active && active_approval_state.is_none() {
                    active_approval_state = Some(card.state);
                }
                if card.state == ApprovalState::Pending {
                    pending = pending.saturating_add(1);
                }
            }
        }
        if is_active {
            active_pending = pending;
        }
        pending_counts.push(pending);
    }

    let mut total = 0u32;
    let mut unread_total = 0u32;
    let mut pending_total = 0u32;
    let mut direct_count = 0u32;
    let mut group_count = 0u32;
    let mut agent_count = 0u32;
    let mut tag_map: BTreeMap<String, (L, u32)> = BTreeMap::new();
    let mut indices = Vec::new();
    let mut search_hits = HashMap::new();

    for (index, chat) in chats.iter().enumerate() {
        total = total.saturating_add(1);
        unread_total = unread_total.saturating_add(chat.unread);
        pending_total = pending_total.saturating_add(pending_counts[index]);
        match chat.kind {
            ChatKind::Direct => direct_count = direct_count.saturating_add(1),
            ChatKind::Group => group_count = group_count.saturating_add(1),
            ChatKind::Agent => agent_count = agent_count.saturating_add(1),
        }
        if let Some(tag) = &chat.tag {
            let entry = tag_map
                .entry(tag.zh.clone())
                .or_insert_with(|| (tag.clone(), 0));
            entry.1 = entry.1.saturating_add(chat.unread);
        }

        let filter_match = match state.filter {
            Filter::All => true,
            Filter::Unread => chat.unread > 0,
            Filter::Needs => pending_counts[index] > 0,
        };
        if !filter_match {
            continue;
        }
        if let Some(kind) = state.kind_filter {
            if chat.kind != kind {
                continue;
            }
        }
        if let Some(tag) = &state.tag_filter {
            if !chat
                .tag
                .as_ref()
                .is_some_and(|chat_tag| chat_tag.zh == *tag)
            {
                continue;
            }
        }
        if query.is_empty() {
            indices.push(index);
            continue;
        }
        let meta_match = chat_meta_matches(chat, &query);
        if meta_match || chat_message_matches(chat, &query) {
            indices.push(index);
            if let Some(hit) = chat_search_hit(chat, &query, state.lang) {
                search_hits.insert(index, hit);
            }
        }
    }

    // Pinned conversations float to the top, keeping server order inside groups.
    indices.sort_by_key(|&index| !chats[index].pinned);

    let mut account_unread = Vec::with_capacity(state.accounts.len());
    let mut account_pending = Vec::with_capacity(state.accounts.len());
    for (index, account) in state.accounts.iter().enumerate() {
        account_unread.push(account.unread_total());
        if index == account_index {
            account_pending.push(pending_total);
        } else {
            account_pending.push(account.pending_total());
        }
    }

    cache.key = Some(key);
    cache.indices = indices;
    cache.search_hits = search_hits;
    cache.pending_counts = pending_counts;
    cache.total = total;
    cache.unread_total = unread_total;
    cache.pending_total = pending_total;
    cache.direct_count = direct_count;
    cache.group_count = group_count;
    cache.agent_count = agent_count;
    cache.tag_summaries = tag_map.into_values().collect();
    cache.active_pending = active_pending;
    cache.active_approval_state = active_approval_state;
    cache.active_message_index = active_message_index;
    cache.account_unread = account_unread;
    cache.account_pending = account_pending;
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ChatSearchKey {
    account_id: String,
    chat_id: String,
    query: String,
    messages_len: usize,
    revision: u64,
}

pub(super) struct ChatSearchCache {
    pub(super) key: ChatSearchKey,
    pub(super) messages: Vec<Message>,
}

impl ChatSearchCache {
    pub(super) fn message_matches(message: &Message, needle: &str) -> bool {
        match &message.kind {
            MessageKind::Text { text } => {
                text.zh.to_lowercase().contains(needle)
                    || text.en.to_lowercase().contains(needle)
                    || message
                        .sender_name(Lang::Zh)
                        .to_lowercase()
                        .contains(needle)
                    || message
                        .sender_name(Lang::En)
                        .to_lowercase()
                        .contains(needle)
            }
            MessageKind::File(card) => {
                card.name.zh.to_lowercase().contains(needle)
                    || card.name.en.to_lowercase().contains(needle)
            }
            MessageKind::Image(card) => {
                card.caption.zh.to_lowercase().contains(needle)
                    || card.caption.en.to_lowercase().contains(needle)
            }
            _ => false,
        }
    }

    pub(super) fn build(account_id: String, chat: &Chat, query: String, revision: u64) -> Self {
        let needle = query.trim().to_lowercase();
        let messages = chat
            .messages
            .iter()
            .filter(|message| Self::message_matches(message, &needle))
            .cloned()
            .collect();
        Self {
            key: ChatSearchKey {
                account_id,
                chat_id: chat.id.clone(),
                query: needle,
                messages_len: chat.messages.len(),
                revision,
            },
            messages,
        }
    }

    pub(super) fn matches(&self, key: &ChatSearchKey) -> bool {
        &self.key == key
    }
}

pub(super) fn chat_search_key(
    account_id: &str,
    chat: &Chat,
    query: &str,
    revision: u64,
) -> ChatSearchKey {
    ChatSearchKey {
        account_id: account_id.to_string(),
        chat_id: chat.id.clone(),
        query: query.trim().to_lowercase(),
        messages_len: chat.messages.len(),
        revision,
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct LinkScanKey {
    account_id: String,
    chat_id: String,
    messages_len: usize,
    revision: u64,
}

pub(super) struct LinkScanCache {
    pub(super) key: LinkScanKey,
    pub(super) urls: Vec<String>,
}

pub(super) fn link_scan_key(account_id: &str, chat: &Chat, revision: u64) -> LinkScanKey {
    LinkScanKey {
        account_id: account_id.to_string(),
        chat_id: chat.id.clone(),
        messages_len: chat.messages.len(),
        revision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_chat_view_matches_model_and_invalidates_on_changes() {
        let mut state = AppState::demo(Lang::Zh, ThemeMode::Dark);
        let mut cache = ChatViewSnapshot::default();
        refresh_chat_view(&mut cache, &state);
        assert_eq!(cache.indices, state.visible_chat_indices());
        assert_eq!(cache.total, 6);
        assert_eq!(cache.unread_total, state.active_account().unread_total());
        assert_eq!(cache.pending_total, state.active_account().pending_total());
        assert_eq!(cache.tag_summaries, state.tag_summaries());
        assert_eq!(
            cache.active_message_index.len(),
            state.active_chat().unwrap().messages.len()
        );
        assert_eq!(
            cache.active_approval_state,
            state
                .active_chat()
                .unwrap()
                .messages
                .iter()
                .find_map(|m| match &m.kind {
                    MessageKind::Approval(card) => Some(card.state),
                    _ => None,
                })
        );
        let first_key = cache.key.clone().expect("key");
        refresh_chat_view(&mut cache, &state);
        assert_eq!(cache.key.as_ref(), Some(&first_key));

        state.search = "定价".into();
        refresh_chat_view(&mut cache, &state);
        assert_eq!(cache.indices, state.visible_chat_indices());
        assert!(cache.search_hits.get(&2).is_some());

        state.set_filter(Filter::Needs);
        refresh_chat_view(&mut cache, &state);
        assert_eq!(cache.indices, state.visible_chat_indices());

        state.set_filter(Filter::All);
        state.search.clear();
        state.send_text("cache invalidation").expect("send");
        refresh_chat_view(&mut cache, &state);
        assert_ne!(cache.key.as_ref(), Some(&first_key));
        assert!(cache
            .active_message_index
            .contains_key(&state.active_chat().unwrap().messages.last().unwrap().id));
    }

    #[test]
    fn chat_search_cache_is_reused_and_invalidated() {
        let state = AppState::demo(Lang::Zh, ThemeMode::Dark);
        let chat = state.active_chat().unwrap();
        let account_revision = state.active_account().view_revision;
        let key = chat_search_key("demo-work", chat, "定价", account_revision);
        let cache =
            ChatSearchCache::build("demo-work".into(), chat, "定价".into(), account_revision);
        assert!(cache.matches(&key));
        assert!(!cache.messages.is_empty());
        let changed = chat_search_key("demo-work", chat, "小岚", account_revision);
        assert!(!cache.matches(&changed));
    }
}
