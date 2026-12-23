//! CPUI view and interaction layer.
//!
//! The layout follows `desktop/ui-concept.html`: a dark account rail, a quiet
//! conversation pane, a chat-first timeline and a collapsible work panel.
//! Domain transitions live in `model.rs`; this file only translates them into
//! widgets and paints the custom visuals (avatars, waveform, landing preview).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{
    App, Appearance, Bitmap, ClipboardImage, Color, ColorStop, CursorIcon, FileDialog, Font,
    FontWeight, GradientShape, IconName, Key, Locale, Painter, Place, Shortcut, Sizing, Style,
    ToastPosition, Ui,
};

use crate::backend::{self, Backend, BackendEvent};
use crate::i18n::{t, Lang};
use crate::model::*;
use crate::platform::{self, SavedAccount, SettingsFile};
use crate::theme::{cpui_theme, Palette};

#[derive(Clone, Debug)]
struct VoiceUi {
    playing: Option<String>,
    started: Instant,
    offset: f32,
}

impl Default for VoiceUi {
    fn default() -> Self {
        Self {
            playing: None,
            started: Instant::now(),
            offset: 0.0,
        }
    }
}

impl VoiceUi {
    fn progress(&self, id: &str, duration_secs: u32) -> f32 {
        if duration_secs == 0 {
            return 0.0;
        }
        if self.playing.as_deref() == Some(id) {
            ((self.offset + self.started.elapsed().as_secs_f32()) / duration_secs as f32).min(1.0)
        } else {
            (self.offset / duration_secs as f32).min(1.0)
        }
    }

    fn playing(&self, id: &str) -> bool {
        self.playing.as_deref() == Some(id)
    }

    fn stop(&mut self) {
        self.playing = None;
        self.offset = 0.0;
    }
}

struct LoginForm {
    endpoint: String,
    email: String,
    password: String,
    token: String,
}

impl Default for LoginForm {
    fn default() -> Self {
        Self {
            endpoint: "https://chat.ruzhila.cn".into(),
            email: String::new(),
            password: String::new(),
            token: String::new(),
        }
    }
}

struct UiState {
    applied_theme: Option<ThemeMode>,
    applied_lang: Option<Lang>,
    search: String,
    login_open: bool,
    login_busy: bool,
    login_form: LoginForm,
    login_error: Option<String>,
    settings_open: bool,
    confirm_remove: Option<usize>,
    group_open: bool,
    group_name: String,
    group_members: String,
    group_error: Option<String>,
    voice: VoiceUi,
    loaded_images: HashMap<String, Bitmap>,
    clipboard: Option<Message>,
    selecting: bool,
    selected: Vec<String>,
    forward_open: bool,
    focus_search: bool,
    remark_input: String,
    remark_for: Option<String>,
    chat_search_open: bool,
    chat_search: String,
    download_attempted: HashSet<String>,
    open_after_download: HashSet<String>,
    member_lists: HashMap<String, Vec<GroupMember>>,
    members_loading: HashSet<String>,
    new_member: String,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            applied_theme: None,
            applied_lang: None,
            search: String::new(),
            login_open: false,
            login_busy: false,
            login_form: LoginForm::default(),
            login_error: None,
            settings_open: false,
            confirm_remove: None,
            group_open: false,
            group_name: String::new(),
            group_members: String::new(),
            group_error: None,
            voice: VoiceUi::default(),
            loaded_images: HashMap::new(),
            clipboard: None,
            selecting: false,
            selected: Vec::new(),
            forward_open: false,
            focus_search: false,
            remark_input: String::new(),
            remark_for: None,
            chat_search_open: false,
            chat_search: String::new(),
            download_attempted: HashSet::new(),
            open_after_download: HashSet::new(),
            member_lists: HashMap::new(),
            members_loading: HashSet::new(),
            new_member: String::new(),
        }
    }
}

pub struct DesktopApp {
    pub state: AppState,
    ui: UiState,
    service: Option<Backend>,
    pending_toasts: Vec<(String, IconName)>,
    recorder: Option<crate::audio::Recorder>,
    record_started: Instant,
    scroll_to_end: bool,
    pending_open_files: Vec<PathBuf>,
    search_shortcut: String,
    select_shortcut: String,
}

impl DesktopApp {
    pub fn new() -> Self {
        let settings = platform::load_settings();
        let lang = Lang::from_code(&settings.lang);
        let theme = ThemeMode::from_code(&settings.theme);
        let include_demo = matches!(
            std::env::var("RESTDESK_DEMO").as_deref(),
            Ok("1") | Ok("true")
        );
        let mut state = AppState::new(lang, theme, include_demo);
        for saved in &settings.accounts {
            let real = RealAccount {
                endpoint: saved.endpoint.clone(),
                user_id: saved.user_id.clone(),
                token: saved.token.clone(),
            };
            let index = state.add_real_account(real, &saved.name, &saved.avatar);
            state.accounts[index].status = AccountStatus::Offline;
        }
        if let Some(active) = &settings.active_account {
            if let Some(index) = state.account_index(active) {
                state.active_account = index;
            }
        }
        Self {
            state,
            ui: UiState::default(),
            service: None,
            pending_toasts: Vec::new(),
            recorder: None,
            record_started: Instant::now(),
            scroll_to_end: false,
            pending_open_files: Vec::new(),
            search_shortcut: if settings.search_shortcut.is_empty() {
                "mod+k".into()
            } else {
                settings.search_shortcut.clone()
            },
            select_shortcut: if settings.select_shortcut.is_empty() {
                "mod-shift-m".into()
            } else {
                settings.select_shortcut.clone()
            },
        }
    }

    fn toast_later(&mut self, text: impl Into<String>, icon: IconName) {
        self.pending_toasts.push((text.into(), icon));
    }

    fn flush_toasts(&mut self, ui: &mut Ui<'_>) {
        for (text, icon) in self.pending_toasts.drain(..) {
            ui.toast(text).icon(icon);
        }
    }

    fn ensure_backend(&mut self, waker: cpui::Waker) {
        if self.service.is_some() {
            return;
        }
        let service = Backend::start(waker);
        // Restore every real account that was saved from a previous run.
        for index in 0..self.state.accounts.len() {
            if let Some(auth) = self.auth_for(index) {
                service.resume(&auth);
            }
        }
        self.service = Some(service);
    }

    fn auth_for(&self, index: usize) -> Option<restsend_sdk::models::AuthInfo> {
        let account = self.state.accounts.get(index)?;
        let real = account.real.as_ref()?;
        let name = if account.name.zh.is_empty() {
            account.name.en.clone()
        } else {
            account.name.zh.clone()
        };
        Some(backend::auth_info_from_real(
            real,
            &name,
            &account.avatar_url,
        ))
    }

    fn persist(&self) {
        let mut accounts = Vec::new();
        for account in &self.state.accounts {
            if let Some(real) = &account.real {
                accounts.push(SavedAccount {
                    endpoint: real.endpoint.clone(),
                    user_id: real.user_id.clone(),
                    token: real.token.clone(),
                    name: if account.name.zh.is_empty() {
                        account.name.en.clone()
                    } else {
                        account.name.zh.clone()
                    },
                    avatar: account.avatar_url.clone(),
                });
            }
        }
        let settings = SettingsFile {
            lang: self.state.lang.code().into(),
            theme: self.state.theme.code().into(),
            search_shortcut: self.search_shortcut.clone(),
            select_shortcut: self.select_shortcut.clone(),
            active_account: self
                .state
                .accounts
                .get(self.state.active_account)
                .map(|a| a.id.clone()),
            accounts,
        };
        let _ = platform::save_settings(&settings);
    }

    fn poll_backend(&mut self) {
        let mut events = Vec::new();
        if let Some(service) = &self.service {
            while let Some(event) = service.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            self.handle_backend_event(event);
        }
    }

    fn handle_backend_event(&mut self, event: BackendEvent) {
        let lang = self.state.lang;
        match event {
            BackendEvent::LoginSucceeded { auth } => {
                self.ui.login_busy = false;
                self.ui.login_open = false;
                self.ui.login_error = None;
                self.ui.login_form.password.clear();
                self.ui.login_form.token.clear();
                let key = backend::session_key(&auth.endpoint, &auth.user_id);
                let display = if auth.name.trim().is_empty() {
                    auth.user_id.clone()
                } else {
                    auth.name.clone()
                };
                let index = self.state.add_real_account(
                    RealAccount {
                        endpoint: auth.endpoint.clone(),
                        user_id: auth.user_id.clone(),
                        token: auth.token.clone(),
                    },
                    &display,
                    &auth.avatar,
                );
                self.state.accounts[index].id = key;
                self.state.accounts[index].status = AccountStatus::Connecting;
                self.stop_voice();
                self.ui.search.clear();
                self.toast_later(t(lang, "added_account"), IconName::Check);
                self.persist();
            }
            BackendEvent::LoginFailed { message } => {
                self.ui.login_busy = false;
                self.ui.login_error = Some(format!("{}: {}", t(lang, "login_failed"), message));
            }
            BackendEvent::AccountStatus {
                account_id,
                status,
                reason,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    account.status = status.clone();
                }
                if matches!(status, AccountStatus::Online) {
                    let active_account = self.state.active_account().id == account_id;
                    let active_topic = if active_account {
                        self.state
                            .active_chat()
                            .filter(|chat| !chat.messages.is_empty())
                            .map(|chat| chat.topic_id.clone())
                    } else {
                        None
                    };
                    if let Some(service) = &self.service {
                        service.sync_now(&account_id);
                        if let Some(topic_id) = active_topic {
                            service.open_chat(&account_id, &topic_id);
                        }
                    }
                }
                if let Some(reason) = reason {
                    if self.state.accounts.iter().any(|a| {
                        a.id == account_id && matches!(a.status, AccountStatus::NeedsReauth)
                    }) {
                        self.toast_later(
                            format!("{}: {reason}", t(lang, "login_failed")),
                            IconName::Shield,
                        );
                    }
                }
            }
            BackendEvent::Conversations { account_id, chats } => {
                // Conversation callbacks can be pages or single updates. Merge them
                // instead of replacing the whole list, otherwise a later one-chat
                // update would erase conversations loaded from cache or an earlier page.
                for chat in chats {
                    self.state.upsert_chat(&account_id, chat);
                }
                let active = self.state.active_account().id == account_id;
                if active {
                    self.zero_active_unread();
                    self.open_active_real_if_needed();
                }
            }
            BackendEvent::GroupCreated { account_id, chat } => {
                let topic = chat.topic_id.clone();
                self.state.upsert_chat(&account_id, chat);
                if self.state.active_account().id == account_id {
                    let _ = self.state.select_chat(&topic);
                    self.open_active_real_if_needed();
                }
                self.toast_later(t(lang, "group_created"), IconName::Check);
            }
            BackendEvent::TopicInfo {
                account_id,
                topic_id,
                name,
                members,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                        chat.name = L::same(name.clone());
                        chat.avatar = Avatar::Initials {
                            initials: L::same(first_letter(&name)),
                            hue: Hue::from_seed(&topic_id),
                        };
                        if members > 0 {
                            chat.members = members;
                            chat.presence =
                                l(&format!("{members} 位成员"), &format!("{members} members"));
                        }
                    }
                }
            }
            BackendEvent::TopicMembers {
                account_id: _,
                topic_id,
                members,
            } => {
                self.ui.members_loading.remove(&topic_id);
                self.ui.member_lists.insert(topic_id, members);
            }
            BackendEvent::GroupActionDone {
                account_id,
                topic_id,
                action,
                target,
            } => {
                match action.as_str() {
                    "leave" | "dismiss" => {
                        if let Some(account) =
                            self.state.accounts.iter_mut().find(|a| a.id == account_id)
                        {
                            if let Some(index) =
                                account.chats.iter().position(|c| c.topic_id == topic_id)
                            {
                                account.chats.remove(index);
                                if account.active_chat.as_deref() == Some(topic_id.as_str()) {
                                    account.active_chat =
                                        account.chats.first().map(|c| c.id.clone());
                                }
                            }
                        }
                        self.ui.member_lists.remove(&topic_id);
                        self.cancel_selection();
                        self.toast_later(t(lang, "group_updated"), IconName::Check);
                    }
                    "rename" => {
                        if let Some(account) =
                            self.state.accounts.iter_mut().find(|a| a.id == account_id)
                        {
                            if let Some(chat) =
                                account.chats.iter_mut().find(|c| c.topic_id == topic_id)
                            {
                                if let Some(name) = target.clone() {
                                    chat.name = L::same(name.clone());
                                    chat.avatar = Avatar::Initials {
                                        initials: L::same(first_letter(&name)),
                                        hue: Hue::from_seed(&topic_id),
                                    };
                                }
                            }
                        }
                        self.toast_later(t(lang, "group_updated"), IconName::Check);
                    }
                    _ => {
                        self.toast_later(t(lang, "group_updated"), IconName::Check);
                    }
                }
                self.ui.members_loading.remove(&topic_id);
                if let Some(service) = &self.service {
                    service.group_action(
                        &account_id,
                        &topic_id,
                        crate::backend::GroupAction::LoadMembers,
                    );
                    service.open_chat(&account_id, &topic_id);
                }
            }
            BackendEvent::Logs {
                account_id,
                topic_id,
                messages,
            } => {
                self.apply_real_logs(&account_id, &topic_id, messages);
            }
            BackendEvent::Incoming {
                account_id,
                topic_id,
                message,
                mentioned,
            } => {
                self.apply_incoming(&account_id, &topic_id, message, mentioned);
            }
            BackendEvent::FileReady {
                account_id,
                topic_id,
                message_id,
                path,
            } => {
                let mut is_image = false;
                let mut open_now = false;
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                        if let Some(message) = chat.message_mut(&message_id) {
                            match &mut message.kind {
                                MessageKind::Image(card) => {
                                    card.source = ImageSource::File(path.clone());
                                    is_image = true;
                                }
                                MessageKind::Voice(card) => {
                                    card.source = VoiceSource::File(path.clone());
                                }
                                MessageKind::File(card) => {
                                    card.source = FileSource::Local(path.clone());
                                    open_now = true;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if is_image {
                    if let Ok(bytes) = std::fs::read(&path) {
                        if let Ok(bitmap) = decode_bitmap(&bytes) {
                            self.ui.loaded_images.insert(message_id.clone(), bitmap);
                        }
                    }
                }
                if open_now && self.ui.open_after_download.remove(&message_id) {
                    self.pending_open_files.push(path);
                }
            }
            BackendEvent::DownloadFailed {
                message_id, reason, ..
            } => {
                self.ui.open_after_download.remove(&message_id);
                self.toast_later(
                    format!("{}: {reason}", t(lang, "image_failed")),
                    IconName::Info,
                );
            }
            BackendEvent::Reactions {
                account_id,
                topic_id,
                target_id,
                reactions,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                        if let Some(target) = chat.message_mut(&target_id) {
                            target.reactions = reactions;
                        }
                    }
                }
            }
            BackendEvent::SendAccepted {
                account_id,
                local_id,
                chat_id,
            } => {
                if let Some(bitmap) = self.ui.loaded_images.remove(&local_id) {
                    self.ui.loaded_images.insert(chat_id.clone(), bitmap);
                }
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    for chat in &mut account.chats {
                        if let Some(message) = chat.message_mut(&local_id) {
                            message.id = chat_id.clone();
                            message.status = Some(MessageStatus::Sent);
                        } else if let Some(message) = chat.message_mut(&chat_id) {
                            message.status = Some(MessageStatus::Sent);
                        } else {
                            continue;
                        }
                        break;
                    }
                }
            }
            BackendEvent::SendFailed {
                account_id,
                local_id,
                reason,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    'outer: for chat in &mut account.chats {
                        for message in &mut chat.messages {
                            if message.id == local_id || message.id == format!("local-{local_id}") {
                                message.status = Some(MessageStatus::Failed);
                                break 'outer;
                            }
                        }
                    }
                }
                self.toast_later(
                    format!("{}: {reason}", t(lang, "send_failed")),
                    IconName::Info,
                );
            }
            BackendEvent::RecallApplied {
                account_id,
                topic_id,
                chat_id,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                        if let Some(message) = chat.message_mut(&chat_id) {
                            message.kind = MessageKind::Recalled;
                            message.reactions.clear();
                            message.quote = None;
                            message.status = None;
                        }
                        if chat.reply_to.as_deref() == Some(chat_id.as_str()) {
                            chat.reply_to = None;
                        }
                    }
                }
            }
            BackendEvent::ImageSent {
                account_id: _,
                local_id: _,
            } => {}
            BackendEvent::OperationFailed { message } => {
                self.toast_later(message, IconName::Info);
            }
        }
    }

    fn apply_real_logs(&mut self, account_id: &str, topic_id: &str, messages: Vec<Message>) {
        let active_account_id = self
            .state
            .accounts
            .get(self.state.active_account)
            .map(|a| a.id.clone());
        let lang = self.state.lang;
        let is_active_account = active_account_id.as_deref() == Some(account_id);
        let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) else {
            return;
        };
        let Some(chat) = account
            .chats
            .iter_mut()
            .find(|c| c.topic_id == topic_id || c.id == topic_id)
        else {
            return;
        };
        let pending: Vec<Message> = chat
            .messages
            .iter()
            .filter(|m| m.id.starts_with("local-") || m.status == Some(MessageStatus::Sending))
            .cloned()
            .collect();
        let previous_reply = chat.reply_to.clone();
        let mut merged = messages;
        for local in pending {
            let already_there = merged.iter().any(|m| same_logical_message(m, &local));
            if !already_there {
                merged.push(local);
            }
        }
        if let Some(last) = merged.iter().rev().find(|m| !m.is_divider()) {
            if let Some(preview) = preview_for_message(last, lang) {
                chat.preview = L::same(preview);
                chat.time = L::same(last.time.clone());
            }
        }
        chat.messages = merged;
        let chat_id = chat.id.clone();
        if previous_reply.is_some()
            && !chat
                .messages
                .iter()
                .any(|m| Some(&m.id) == previous_reply.as_ref())
        {
            chat.reply_to = None;
        }
        if is_active_account && account.active_chat.as_deref() == Some(chat_id.as_str()) {
            chat.unread = 0;
        }
    }

    fn apply_incoming(
        &mut self,
        account_id: &str,
        topic_id: &str,
        message: Message,
        mentioned: bool,
    ) {
        let lang = self.state.lang;
        let active_account_id = self
            .state
            .accounts
            .get(self.state.active_account)
            .map(|a| a.id.clone());
        let same_account = active_account_id.as_deref() == Some(account_id);
        let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) else {
            return;
        };
        if !account.chats.iter().any(|c| c.topic_id == topic_id) {
            let sender = message.sender.clone().unwrap_or_else(|| {
                L::same(if lang == Lang::Zh {
                    "新会话"
                } else {
                    "New chat"
                })
            });
            let name = sender.zh.clone();
            let hue = message.hue;
            account.chats.insert(
                0,
                Chat {
                    id: topic_id.to_string(),
                    topic_id: topic_id.to_string(),
                    name: sender,
                    kind: ChatKind::Direct,
                    avatar: Avatar::Initials {
                        initials: L::same(first_letter(&name)),
                        hue,
                    },
                    presence: L::same(""),
                    preview: L::same(""),
                    time: L::same(""),
                    unread: 0,
                    mentions: 0,
                    muted: false,
                    remark: None,
                    pinned: false,
                    thread: None,
                    messages: Vec::new(),
                    draft: String::new(),
                    reply_to: None,
                    picker_for: None,
                    members: 2,
                },
            );
            if account.active_chat.is_none() {
                account.active_chat = Some(topic_id.to_string());
            }
        }
        let active = account.active_chat.as_deref() == Some(topic_id);
        let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) else {
            return;
        };
        if let Some(existing) = chat.message_mut(&message.id) {
            *existing = message;
            return;
        }
        if let Some(preview) = preview_for_message(&message, lang) {
            chat.preview = L::same(preview);
            chat.time = L::same(message.time.clone());
        }
        chat.messages.push(message);
        if same_account && active {
            chat.unread = 0;
            chat.mentions = 0;
        } else {
            chat.unread = chat.unread.saturating_add(1);
            if mentioned {
                chat.mentions = chat.mentions.saturating_add(1);
            }
        }
    }

    fn zero_active_unread(&mut self) {
        let Some(account) = self.state.accounts.get_mut(self.state.active_account) else {
            return;
        };
        let active = account.active_chat.clone();
        if let Some(chat) = account
            .chats
            .iter_mut()
            .find(|c| Some(&c.id) == active.as_ref())
        {
            chat.unread = 0;
        }
    }

    fn open_active_real_if_needed(&mut self) {
        let active_index = self.state.active_account;
        let Some(account) = self.state.accounts.get(active_index) else {
            return;
        };
        if account.real.is_none() {
            return;
        }
        let Some(chat) = self.state.active_chat() else {
            return;
        };
        if !chat.messages.is_empty() || chat.topic_id.is_empty() {
            return;
        }
        if let Some(service) = &self.service {
            service.open_chat(&account.id, &chat.topic_id);
        }
    }

    fn tr(&self, key: &str) -> &'static str {
        t(self.state.lang, key)
    }

    fn sync_visuals(&mut self, ui: &mut Ui<'_>) {
        let lang = self.state.lang;
        let theme = self.state.theme;
        if self.ui.applied_theme != Some(theme) {
            ui.set_themes(cpui_theme(ThemeMode::Light), cpui_theme(ThemeMode::Dark));
            ui.set_appearance(match theme {
                ThemeMode::Light => Appearance::Light,
                ThemeMode::Dark => Appearance::Dark,
            });
            self.ui.applied_theme = Some(theme);
        }
        if self.ui.applied_lang != Some(lang) {
            ui.set_locale(match lang {
                Lang::Zh => Locale::zh_cn(),
                Lang::En => Locale::en(),
            });
            self.ui.applied_lang = Some(lang);
        }
    }

    fn finish_voice(&mut self) {
        if let Some(id) = self.ui.voice.playing.clone() {
            let duration = self
                .state
                .active_chat()
                .and_then(|chat| chat.message(&id))
                .and_then(|message| match &message.kind {
                    MessageKind::Voice(v) => Some(v.duration_secs),
                    _ => None,
                });
            let Some(duration) = duration else {
                self.ui.voice.stop();
                return;
            };
            if self.ui.voice.progress(&id, duration) >= 1.0 {
                self.ui.voice.stop();
            }
        }
    }

    fn stop_voice(&mut self) {
        self.ui.voice.stop();
    }

    fn publish_demo_or_local(&mut self, _ui: &mut Ui<'_>, sent: &SentMessage) {
        let active = self.state.active_account;
        let Some(account) = self.state.accounts.get(active) else {
            return;
        };
        if account.real.is_none() {
            return;
        }
        if let Some(service) = &self.service {
            service.send_text(
                &account.id,
                &sent.topic_id,
                &sent.local_id,
                &sent.text,
                sent.quote_chat_id.clone(),
            );
        }
    }

    fn submit_current(&mut self, ui: &mut Ui<'_>, draft: &str) {
        let Some(sent) = self.state.send_text(draft) else {
            return;
        };
        self.scroll_to_end = true;
        self.publish_demo_or_local(ui, &sent);
    }

    /// Starts a microphone capture, or stops and sends the one in progress.
    fn toggle_recording(&mut self, ui: &mut Ui<'_>) {
        if self.recorder.is_some() {
            self.stop_recording(ui);
            return;
        }
        match crate::audio::Recorder::start() {
            Ok(recorder) => {
                self.recorder = Some(recorder);
                self.record_started = Instant::now();
            }
            Err(error) => {
                let lang = self.state.lang;
                ui.toast(format!("{}: {error}", t(lang, "mic_unavailable")));
            }
        }
    }

    fn cancel_recording(&mut self) {
        self.recorder = None;
    }

    /// Picks a destination for the current multi-selection and forwards every
    /// selected message (text / local image / local voice / local file).
    fn forward_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let current = self
            .state
            .active_chat()
            .map(|c| c.id.clone())
            .unwrap_or_default();
        let chats: Vec<Chat> = self
            .state
            .active_account()
            .chats
            .iter()
            .filter(|c| c.id != current)
            .cloned()
            .collect();
        let mut target: Option<String> = None;
        let mut close = false;
        let scrim = if p.is_dark {
            Color::hex(0x000000).alpha(0.5)
        } else {
            Color::hex(0x081512).alpha(0.24)
        };
        ui.overlay(Place::Fill)
            .fill()
            .bg(scrim)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w(400.0)
                        .p(20.0)
                        .gap(10.0)
                        .bg(p.surface)
                        .border(1.0, p.line)
                        .rounded(18.0),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            ui.text(t(lang, "forward_to"))
                                .text_size(16.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    if chats.is_empty() {
                        ui.text(t(lang, "empty_title"))
                            .text_size(12.0)
                            .text_color(p.muted);
                    }
                    for chat in &chats {
                        let ring = p.surface;
                        let (_, resp) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .px(8.0)
                                    .py(7.0)
                                    .gap(10.0)
                                    .items_center()
                                    .rounded(11.0),
                            )
                            .children_with_response(|ui| {
                                draw_avatar(ui, &chat.avatar, 32.0, ring, p);
                                ui.column().w_fill().gap(1.0).children(|ui| {
                                    ui.text(chat.display_name(lang))
                                        .text_size(12.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.ink)
                                        .truncate();
                                    ui.text(chat.presence.get(lang))
                                        .text_size(10.5)
                                        .text_color(p.muted)
                                        .truncate();
                                });
                                ui.icon(IconName::ArrowUpRight)
                                    .size(14.0)
                                    .text_color(p.muted);
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            target = Some(chat.id.clone());
                        }
                    }
                });
            });
        if close {
            self.ui.forward_open = false;
        }
        if let Some(target_id) = target {
            self.forward_selected_to(ui, &target_id);
        }
    }

    fn forward_one(&mut self, ui: &mut Ui<'_>, message: &Message) {
        let lang = self.state.lang;
        match &message.kind {
            MessageKind::Text { text } => {
                let forwarded = format!("↪ {}", text.get(lang));
                if let Some(sent) = self.state.send_text(&forwarded) {
                    self.scroll_to_end = true;
                    self.publish_demo_or_local(ui, &sent);
                }
            }
            MessageKind::Image(card) => match &card.source {
                ImageSource::File(path) if path.exists() => {
                    self.handle_image_file(ui, path.clone());
                }
                _ if self.ui.loaded_images.contains_key(&message.id) => {
                    self.ui.clipboard = Some(message.clone());
                    self.paste_clipboard(ui);
                }
                _ => {
                    ui.toast(t(lang, "image_failed"));
                }
            },
            MessageKind::File(card) => match &card.source {
                FileSource::Local(path) if path.exists() => {
                    self.handle_file_path(ui, path.clone());
                }
                _ => {
                    ui.toast(t(lang, "image_failed"));
                }
            },
            MessageKind::Voice(card) => match &card.source {
                VoiceSource::File(path) if path.exists() => {
                    self.send_voice_file(
                        ui,
                        path.clone(),
                        card.duration_secs,
                        card.waveform.clone(),
                    );
                }
                _ => {
                    ui.toast(t(lang, "voice_note"));
                }
            },
            _ => {}
        }
    }

    fn forward_selected_to(&mut self, ui: &mut Ui<'_>, target_chat_id: &str) {
        let lang = self.state.lang;
        let selected = self.ui.selected.clone();
        let messages: Vec<Message> = self
            .state
            .active_chat()
            .map(|chat| {
                selected
                    .iter()
                    .filter_map(|id| chat.message(id).cloned())
                    .collect()
            })
            .unwrap_or_default();
        self.ui.forward_open = false;
        if messages.is_empty() || !self.state.select_chat(target_chat_id) {
            self.cancel_selection();
            return;
        }
        self.stop_voice();
        self.recorder = None;
        for message in &messages {
            self.forward_one(ui, message);
        }
        self.scroll_to_end = true;
        self.cancel_selection();
        self.toast_later(t(lang, "forwarded"), IconName::Check);
    }

    fn cancel_selection(&mut self) {
        self.ui.selecting = false;
        self.ui.selected.clear();
        self.ui.forward_open = false;
    }

    fn toggle_select_mode(&mut self) {
        if self.ui.selecting {
            self.cancel_selection();
        } else {
            self.ui.selecting = true;
            self.ui.selected.clear();
            self.ui.forward_open = false;
        }
    }

    fn toggle_selected(&mut self, message_id: &str) {
        if let Some(index) = self.ui.selected.iter().position(|id| id == message_id) {
            self.ui.selected.remove(index);
        } else {
            self.ui.selected.push(message_id.to_string());
        }
    }

    fn send_voice_file(
        &mut self,
        _ui: &mut Ui<'_>,
        path: PathBuf,
        duration_secs: u32,
        waveform: Vec<f32>,
    ) -> bool {
        let active = self.state.active_account;
        let is_real = self
            .state
            .accounts
            .get(active)
            .is_some_and(|a| a.real.is_some());
        let account_id = self
            .state
            .accounts
            .get(active)
            .map(|a| a.id.clone())
            .unwrap_or_default();
        let Some(sent) = self.state.send_voice(path.clone(), duration_secs, waveform) else {
            return false;
        };
        self.scroll_to_end = true;
        if is_real {
            if let Some(service) = &self.service {
                service.send_voice(
                    &account_id,
                    &sent.topic_id,
                    &sent.local_id,
                    path,
                    duration_secs,
                );
            }
        }
        true
    }

    /// Pastes the in-app file clipboard (image / voice / file) or a system
    /// clipboard image into the current conversation. Plain text falls back to
    /// the normal text paste path.
    fn paste_clipboard(&mut self, ui: &mut Ui<'_>) {
        let lang = self.state.lang;
        if let Some(message) = self.ui.clipboard.clone() {
            match &message.kind {
                MessageKind::Image(card) => {
                    if let ImageSource::File(path) = &card.source {
                        if path.exists() {
                            self.handle_image_file(ui, path.clone());
                            return;
                        }
                    }
                    if let Some(bitmap) = self.ui.loaded_images.get(&message.id).cloned() {
                        if let Some(image) = ClipboardImage::from_bitmap(&bitmap) {
                            if let Some(path) = write_clipboard_image(&image) {
                                self.handle_image_file(ui, path);
                                return;
                            }
                        }
                    }
                }
                MessageKind::File(card) => {
                    if let FileSource::Local(path) = &card.source {
                        if path.exists() && self.handle_file_path(ui, path.clone()) {
                            return;
                        }
                    }
                }
                MessageKind::Voice(card) => {
                    if let VoiceSource::File(path) = &card.source {
                        if path.exists()
                            && self.send_voice_file(
                                ui,
                                path.clone(),
                                card.duration_secs,
                                card.waveform.clone(),
                            )
                        {
                            return;
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(image) = ui.clipboard_image() {
            if let Some(path) = write_clipboard_image(&image) {
                self.handle_image_file(ui, path);
                return;
            }
        }
        if let Some(text) = ui.clipboard_text() {
            if !text.is_empty() {
                let draft = self
                    .state
                    .active_chat()
                    .map(|c| c.draft.clone())
                    .unwrap_or_default();
                let combined = if draft.is_empty() {
                    text
                } else {
                    format!("{draft} {text}")
                };
                self.state.set_draft(combined);
                return;
            }
        }
        self.toast_later(t(lang, "clipboard_empty"), IconName::Info);
    }

    fn stop_recording(&mut self, ui: &mut Ui<'_>) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        let lang = self.state.lang;
        match recorder.stop() {
            Ok(recorded) => {
                self.send_voice_file(ui, recorded.path, recorded.duration_secs, recorded.waveform);
            }
            Err(error) => {
                ui.toast(format!("{}: {error}", t(lang, "voice_note")));
            }
        }
    }

    /// Starts missing downloads for the active real conversation. Each media
    /// message is attempted once; failures stay visible as placeholders.
    fn request_missing_media(&mut self) {
        let account_index = self.state.active_account;
        let Some(account) = self.state.accounts.get(account_index) else {
            return;
        };
        if account.real.is_none() {
            return;
        }
        let account_id = account.id.clone();
        let Some(chat) = self
            .state
            .active_chat()
            .filter(|c| !c.messages.is_empty())
            .cloned()
        else {
            return;
        };
        let topic_id = chat.topic_id.clone();
        let mut requests: Vec<(String, String)> = Vec::new();
        for message in &chat.messages {
            let key = format!("{account_id}:{}", message.id);
            if self.ui.download_attempted.contains(&key) {
                continue;
            }
            let url = match &message.kind {
                MessageKind::Image(card) => match &card.source {
                    ImageSource::Remote(url) => Some(url.clone()),
                    _ => None,
                },
                MessageKind::Voice(card) => match &card.source {
                    VoiceSource::Remote { url, .. } => Some(url.clone()),
                    _ => None,
                },
                MessageKind::File(card) => match &card.source {
                    FileSource::Remote { url, .. } => Some(url.clone()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(url) = url {
                self.ui.download_attempted.insert(key);
                requests.push((message.id.clone(), url));
            }
        }
        if let Some(service) = &self.service {
            for (message_id, url) in requests {
                service.download_attachment(&account_id, &topic_id, &message_id, &url);
            }
        }
    }

    fn handle_attachment_file(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") {
            self.handle_image_file(ui, path);
        } else {
            self.handle_file_path(ui, path);
        }
    }

    fn handle_file_path(&mut self, _ui: &mut Ui<'_>, path: PathBuf) -> bool {
        let active = self.state.active_account;
        let is_real = self
            .state
            .accounts
            .get(active)
            .is_some_and(|a| a.real.is_some());
        let account_id = self
            .state
            .accounts
            .get(active)
            .map(|a| a.id.clone())
            .unwrap_or_default();
        let Some(sent) = self.state.send_file(path.clone()) else {
            return false;
        };
        self.scroll_to_end = true;
        if is_real {
            if let Some(service) = &self.service {
                service.send_file(
                    &account_id,
                    &sent.topic_id,
                    &sent.local_id,
                    path,
                    sent.quote_chat_id.clone(),
                );
            }
        }
        true
    }

    /// Decodes a picked image, shows it immediately and publishes it when the
    /// active account is a real RestSend account.
    fn handle_image_file(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        let lang = self.state.lang;
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                ui.toast(format!("{}: {error}", t(lang, "image_failed")));
                return;
            }
        };
        let bitmap = match decode_bitmap(&bytes) {
            Ok(bitmap) => bitmap,
            Err(error) => {
                ui.toast(format!("{}: {error}", t(lang, "image_failed")));
                return;
            }
        };
        let active = self.state.active_account;
        let is_real = self
            .state
            .accounts
            .get(active)
            .is_some_and(|a| a.real.is_some());
        let account_id = self
            .state
            .accounts
            .get(active)
            .map(|a| a.id.clone())
            .unwrap_or_default();
        let Some(sent) = self.state.send_image(path.clone()) else {
            return;
        };
        self.ui.loaded_images.insert(sent.local_id.clone(), bitmap);
        if is_real {
            if let Some(service) = &self.service {
                service.send_image(
                    &account_id,
                    &sent.topic_id,
                    &sent.local_id,
                    path,
                    sent.quote_chat_id.clone(),
                );
            }
        }
    }

    /// Applies a message-level interaction after the list has finished rendering.
    fn apply_message_action(&mut self, ui: &mut Ui<'_>, p: &Palette, action: MsgAction) {
        let lang = self.state.lang;
        match action {
            MsgAction::Reply(id) => {
                if self.state.set_reply_target(&id) {
                    // The composer shows the reply banner on the next frame.
                } else {
                    ui.toast(t(lang, "recall_own_only"));
                }
            }
            MsgAction::Picker(id) => self.state.toggle_picker(&id),
            MsgAction::React(id, kind) => {
                let account_id = self.state.active_account().id.clone();
                let topic_id = self
                    .state
                    .active_chat()
                    .map(|c| c.topic_id.clone())
                    .unwrap_or_default();
                let is_real = self.state.active_account().real.is_some();
                let was_mine = self
                    .state
                    .active_chat()
                    .and_then(|c| c.message(&id))
                    .is_some_and(|m| m.reactions.iter().any(|r| r.kind == kind && r.mine));
                let ok = self.state.toggle_reaction(&id, kind);
                if !ok {
                    ui.toast(t(lang, "recall_own_only"));
                } else if is_real && !id.starts_with("local-") {
                    if let Some(service) = &self.service {
                        service.react(&account_id, &topic_id, &id, kind.key(), !was_mine);
                    }
                }
            }
            MsgAction::Recall(id) => {
                let account_id = self.state.active_account().id.clone();
                let topic_id = self
                    .state
                    .active_chat()
                    .map(|c| c.topic_id.clone())
                    .unwrap_or_default();
                let is_real = self.state.active_account().real.is_some();
                let ok = self.state.recall_message(&id);
                if ok {
                    if is_real && !id.starts_with("local-") {
                        if let Some(service) = &self.service {
                            service.recall(&account_id, &topic_id, &id);
                        }
                    }
                    ui.toast(t(lang, "recall_done"));
                } else {
                    ui.toast(t(lang, "recall_own_only"));
                }
            }
            MsgAction::Copy(id) => {
                let Some(message) = self
                    .state
                    .active_chat()
                    .and_then(|c| c.message(&id))
                    .cloned()
                else {
                    return;
                };
                match &message.kind {
                    MessageKind::Text { text } => ui.copy_text(text.get(lang)),
                    MessageKind::Image(card) => {
                        if let Some(bitmap) = self.ui.loaded_images.get(&id) {
                            if let Some(image) = ClipboardImage::from_bitmap(bitmap) {
                                ui.copy_image(image);
                            } else {
                                ui.copy_text(card.caption.get(lang));
                            }
                        } else {
                            ui.copy_text(card.caption.get(lang));
                        }
                    }
                    MessageKind::File(card) => {
                        if let FileSource::Local(path) = &card.source {
                            ui.copy_text(path.to_string_lossy().to_string());
                        } else {
                            ui.copy_text(card.name.get(lang));
                        }
                    }
                    MessageKind::Voice(card) => {
                        if let VoiceSource::File(path) = &card.source {
                            ui.copy_text(path.to_string_lossy().to_string());
                        }
                    }
                    _ => {}
                }
                self.ui.clipboard = Some(message);
                ui.toast(t(lang, "copied"));
            }
            MsgAction::Approve(id) => {
                if self.state.resolve_approval(&id, true) {
                    ui.toast(t(lang, "approved_toast"));
                }
            }
            MsgAction::Deny(id) => {
                if self.state.resolve_approval(&id, false) {
                    ui.toast(t(lang, "denied_toast"));
                }
            }
            MsgAction::Artifact(name) => {
                ui.toast(format!("{} · {}", t(lang, "artifacts"), name));
            }
            MsgAction::Voice(id, duration) => {
                if self.ui.voice.playing(&id) {
                    self.ui.voice.offset = self.ui.voice.progress(&id, duration) * duration as f32;
                    self.ui.voice.playing = None;
                } else {
                    let source = self
                        .state
                        .active_chat()
                        .and_then(|chat| chat.message(&id))
                        .and_then(|message| match &message.kind {
                            MessageKind::Voice(card) => Some(card.source.clone()),
                            _ => None,
                        });
                    match source {
                        Some(VoiceSource::Unavailable) | Some(VoiceSource::Remote { .. }) => {
                            ui.toast(t(lang, "voice_note"));
                            return;
                        }
                        Some(VoiceSource::File(path)) => {
                            if let Err(error) = crate::audio::play_file(&path) {
                                ui.toast(format!("{}: {error}", t(lang, "voice_note")));
                                return;
                            }
                        }
                        _ => {}
                    }
                    if self.ui.voice.offset >= duration as f32 {
                        self.ui.voice.offset = 0.0;
                    }
                    self.ui.voice.playing = Some(id);
                    self.ui.voice.started = Instant::now();
                }
            }
            MsgAction::OpenFile(id) => {
                let Some(message) = self
                    .state
                    .active_chat()
                    .and_then(|c| c.message(&id))
                    .cloned()
                else {
                    return;
                };
                let MessageKind::File(card) = &message.kind else {
                    return;
                };
                match &card.source {
                    FileSource::Local(path) if path.exists() => open_path_external(ui, path),
                    FileSource::Remote { url, .. } => {
                        let url = url.clone();
                        self.ui.open_after_download.insert(id.clone());
                        let key = format!("open:{id}");
                        if self.ui.download_attempted.insert(key) {
                            let account = self.state.active_account().id.clone();
                            let topic = self
                                .state
                                .active_chat()
                                .map(|c| c.topic_id.clone())
                                .unwrap_or_default();
                            if let Some(service) = &self.service {
                                service.download_attachment(&account, &topic, &id, &url);
                            }
                            ui.toast(format!("{} …", t(lang, "image_loading")));
                        }
                    }
                    _ => {
                        ui.toast(t(lang, "image_failed"));
                    }
                }
            }
        }
        let _ = p;
    }
}

enum MsgAction {
    Reply(String),
    Picker(String),
    React(String, ReactionKind),
    Recall(String),
    Copy(String),
    Approve(String),
    Deny(String),
    Artifact(String),
    Voice(String, u32),
    OpenFile(String),
}

enum PrefAction {
    TogglePin(String),
    ToggleMute(String),
    SaveRemark(String),
}

enum GroupUiAction {
    Add(String),
    Remove(String),
    SetAdmin { user_id: String, admin: bool },
    Transfer(String),
    Leave,
    Dismiss,
}

fn first_letter(name: &str) -> String {
    name.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

fn preview_for_message(message: &Message, lang: Lang) -> Option<String> {
    match &message.kind {
        MessageKind::Text { text } => Some(text.get(lang).to_string()),
        MessageKind::Image(card) if !card.caption.zh.is_empty() => {
            Some(card.caption.get(lang).to_string())
        }
        MessageKind::Image(_) => Some(t(lang, "image_placeholder").to_string()),
        MessageKind::Voice(_) => Some(t(lang, "voice_message").to_string()),
        MessageKind::File(card) => Some(card.name.get(lang).to_string()),
        MessageKind::Recalled => match lang {
            Lang::Zh => Some(format!(
                "{} 撤回了一条消息",
                if message.from == Sender::Me {
                    "你"
                } else {
                    message.sender_name(lang)
                }
            )),
            Lang::En => Some(format!(
                "{} recalled a message",
                if message.from == Sender::Me {
                    "You"
                } else {
                    message.sender_name(lang)
                }
            )),
        },
        _ => None,
    }
}

fn same_logical_message(a: &Message, b: &Message) -> bool {
    a.id == b.id
}

fn write_clipboard_image(image: &ClipboardImage) -> Option<PathBuf> {
    let dir = platform::data_dir().join("clipboard");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("paste-{}.png", now_millis()));
    std::fs::write(&path, image.png()).ok()?;
    Some(path)
}

fn decode_bitmap(bytes: &[u8]) -> Result<Bitmap, String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Bitmap::from_png(bytes).map_err(|e| e.to_string())
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        Bitmap::from_jpeg(bytes).map_err(|e| e.to_string())
    } else {
        Err("unsupported image format".into())
    }
}

fn open_path_external(ui: &mut Ui<'_>, path: &std::path::Path) {
    if !path.exists() {
        return;
    }
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
    if result.is_err() {
        ui.toast(path.to_string_lossy().to_string());
    }
}

fn shortcut_pressed(ui: &Ui<'_>, shortcut: &str) -> bool {
    Shortcut::parse(shortcut)
        .map(|sc| ui.shortcut_pressed(sc))
        .unwrap_or(false)
}

impl App for DesktopApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.sync_visuals(ui);
        // Notifications belong at the top of the window, away from the composer.
        ui.set_toast_position(ToastPosition::TopCenter);
        let waker = ui.waker();
        self.ensure_backend(waker);
        self.poll_backend();
        self.flush_toasts(ui);
        for path in std::mem::take(&mut self.pending_open_files) {
            open_path_external(ui, &path);
        }
        self.finish_voice();

        if ui.key_pressed(Key::Escape) {
            if self.ui.login_open && !self.ui.login_busy {
                self.ui.login_open = false;
                self.ui.login_error = None;
            } else if self.ui.forward_open {
                self.ui.forward_open = false;
            } else if self.ui.selecting {
                self.cancel_selection();
            } else if self.ui.group_open {
                self.ui.group_open = false;
                self.ui.group_error = None;
            } else if self.ui.settings_open {
                self.ui.settings_open = false;
                self.ui.confirm_remove = None;
            } else {
                self.state.close_picker();
            }
        }

        let p = Palette::of(self.state.theme);
        let (w, h) = ui.window_size();

        if self.state.accounts.is_empty() {
            self.welcome_screen(ui, &p, w, h);
            return;
        }

        // Keyboard shortcuts (configurable for search / multi-select) and paste.
        if !self.ui.login_open && !self.ui.group_open {
            let search_sc = self.search_shortcut.clone();
            let select_sc = self.select_shortcut.clone();
            if shortcut_pressed(ui, &search_sc) {
                self.ui.focus_search = true;
            }
            if shortcut_pressed(ui, &select_sc) {
                self.toggle_select_mode();
            }
            if shortcut_pressed(ui, "mod-shift-v") && !self.ui.selecting && !self.ui.settings_open {
                self.paste_clipboard(ui);
            }
        }

        let compact = w < 1280.0;
        let rail_w = if w < 1100.0 { 60.0 } else { 68.0 };
        let list_w = if compact { 292.0 } else { 326.0 };
        let panel_w = if compact { 262.0 } else { 288.0 };
        let panel_visible = self.state.panel_open;

        ui.row().w(w).h(h).gap(0.0).bg(p.chat_bg).children(|ui| {
            self.account_rail(ui, &p, rail_w);
            self.chat_list_pane(ui, &p, list_w, compact);
            self.chat_pane(ui, &p, compact);
            if panel_visible {
                self.context_panel(ui, &p, panel_w, compact);
            }
        });

        if self.ui.settings_open {
            self.settings_modal(ui, &p);
        }
        if self.ui.login_open {
            self.login_modal(ui, &p);
        }
        if self.ui.group_open {
            self.group_modal(ui, &p);
        }
        if self.ui.forward_open {
            self.forward_modal(ui, &p);
        }

        if self.ui.voice.playing.is_some() || self.recorder.is_some() {
            ui.request_repaint_after(Duration::from_millis(60));
        }
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Account rail
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn switch_account_ui(&mut self, index: usize) {
        if self.state.switch_account(index) {
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.chat_search_open = false;
            self.ui.chat_search.clear();
            self.stop_voice();
            self.recorder = None;
            self.ui.search.clear();
            self.open_active_real_if_needed();
            self.persist();
        }
    }

    fn select_chat_ui(&mut self, chat_id: &str) {
        let previous = self.state.active_chat().map(|c| c.id.clone());
        let changed = previous.as_deref() != Some(chat_id);
        if self.state.select_chat(chat_id) && changed {
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.chat_search_open = false;
            self.ui.chat_search.clear();
            self.stop_voice();
            self.recorder = None;
            let active = self.state.active_account;
            if let Some(account) = self.state.accounts.get(active) {
                if account.real.is_some() {
                    if let Some(chat) = self.state.active_chat() {
                        let topic_id = chat.topic_id.clone();
                        if let Some(service) = &self.service {
                            service.open_chat(&account.id, &topic_id);
                        }
                    }
                }
            }
        }
    }

    fn account_rail(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) {
        let lang = self.state.lang;
        let mut switch_to = None;
        let mut add_account = false;
        let mut toggle_theme = false;
        let mut open_settings = false;
        let theme = self.state.theme;

        ui.column()
            .w(width)
            .h_fill()
            .bg_gradient(p.rail_gradient())
            .items_center()
            .py(14.0)
            .justify_between()
            .children(|ui| {
                ui.column().w_fill().items_center().gap(0.0).children(|ui| {
                    // Brand mark
                    ui.container(
                        Style::row()
                            .size(38.0, 38.0)
                            .items_center()
                            .justify_center()
                            .rounded(13.0)
                            .bg(p.rail_ink.alpha(0.09))
                            .border(1.0, p.rail_ink.alpha(0.13)),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Sparkle).size(19.0).text_color(p.rail_ink);
                    });
                    ui.container(
                        Style::row()
                            .w(24.0)
                            .h(1.0)
                            .bg(p.rail_ink.alpha(0.12))
                            .my(13.0),
                    );

                    for (idx, account) in self.state.accounts.iter().enumerate() {
                        let active = idx == self.state.active_account;
                        let unread = account.unread_total();
                        let pending = account.pending_total();
                        let resp = ui.canvas(46.0, 46.0).track_pointer().paint(|paint| {
                            draw_account_avatar(paint, account, active, unread, pending, p);
                        });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        ui.tooltip(
                            &resp,
                            format!("{} · {}", account.name.get(lang), account.kind.get(lang)),
                        );
                        if resp.clicked() {
                            switch_to = Some(idx);
                        }
                        ui.container(Style::row().h(10.0));
                    }

                    let (_, add_resp) = ui
                        .container(
                            Style::row()
                                .size(42.0, 42.0)
                                .items_center()
                                .justify_center()
                                .rounded(14.0)
                                .border(1.0, p.rail_ink.alpha(0.24))
                                .border_dashed(),
                        )
                        .children_with_response(|ui| {
                            ui.icon(IconName::Plus)
                                .size(18.0)
                                .text_color(p.rail_ink.alpha(0.68));
                        });
                    if add_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&add_resp, t(lang, "add_account_tip"));
                    if add_resp.clicked() {
                        add_account = true;
                    }
                });

                ui.column().w_fill().items_center().gap(4.0).children(|ui| {
                    if rail_icon_button(
                        ui,
                        if theme == ThemeMode::Dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        t(lang, "switch_theme_tip"),
                        p,
                    ) {
                        toggle_theme = true;
                    }
                    if rail_icon_button(ui, IconName::Settings, t(lang, "settings"), p) {
                        open_settings = true;
                    }
                });
            });

        if let Some(idx) = switch_to {
            self.switch_account_ui(idx);
        }
        if toggle_theme {
            self.state.toggle_theme();
            self.persist();
        }
        if add_account {
            self.ui.login_open = true;
            self.ui.login_error = None;
        }
        if open_settings {
            self.ui.settings_open = true;
            self.ui.confirm_remove = None;
        }
    }
}

fn rail_icon_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(36.0, 36.0)
                .items_center()
                .justify_center()
                .rounded(11.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon).size(18.0).text_color(p.rail_ink.alpha(0.64));
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

fn paint_centered_text(
    p: &mut Painter<'_>,
    font: Font,
    text: &str,
    cx: f32,
    cy: f32,
    color: Color,
) {
    let width = p.measure(font, text);
    let top = cy - font.size * 0.56;
    p.text(font, (cx - width / 2.0, top), text, color);
}

fn paint_gradient_circle(
    p: &mut Painter<'_>,
    rect: cpui::Rect,
    radius: f32,
    a: Color,
    b: Color,
    stops: &[ColorStop],
) {
    p.fill_gradient(rect, radius, GradientShape::Linear(145.0), stops);
    let _ = (a, b);
}

fn account_initial(account: &Account, lang: Lang) -> &str {
    account.initials.get(lang)
}

fn draw_account_avatar(
    p: &mut Painter<'_>,
    account: &Account,
    active: bool,
    unread: u32,
    pending: u32,
    palette: &Palette,
) {
    let (start, end, text_color) = palette.hue(account.hue);
    if active {
        p.rounded(
            cpui::Rect::new(1.0, 1.0, 44.0, 44.0),
            15.0,
            Color::hex(0xcdebdf),
        );
    }
    let rect = cpui::Rect::new(4.0, 4.0, 38.0, 38.0);
    paint_gradient_circle(
        p,
        rect,
        13.0,
        start,
        end,
        &[ColorStop::new(start, 0.0), ColorStop::new(end, 1.0)],
    );
    let name = account_initial(account, Lang::Zh);
    let initial = if name.chars().count() <= 2 && !name.is_ascii() {
        account
            .initials
            .zh
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into())
    } else {
        name.to_string()
    };
    let initial = if account.initials.zh.is_ascii() {
        account.initials.zh.clone()
    } else {
        initial
    };
    let font = Font::ui(14.0).weight(FontWeight::SEMIBOLD);
    paint_centered_text(p, font, &initial, 23.0, 23.0, text_color);

    if pending > 0 {
        p.circle((9.0, 9.0), 5.0, 0.0, palette.rail);
        p.rounded(
            cpui::Rect::new(5.5, 5.5, 7.0, 7.0),
            3.5,
            Color::hex(0xe8b25e),
        );
    }
    if unread > 0 {
        p.circle((37.0, 37.0), 10.0, 0.0, palette.rail);
        p.rounded(
            cpui::Rect::new(28.0, 28.0, 18.0, 18.0),
            9.0,
            Color::hex(0xe9b35d),
        );
        let label = if unread > 99 {
            "99+".to_string()
        } else {
            unread.to_string()
        };
        paint_centered_text(
            p,
            Font::ui(9.0).weight(FontWeight::BOLD),
            &label,
            37.0,
            37.0,
            Color::hex(0x2a1a02),
        );
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Avatars
// ──────────────────────────────────────────────────────────────────────────

fn draw_avatar(ui: &mut Ui<'_>, avatar: &Avatar, size: f32, ring: Color, p: &Palette) {
    let avatar = avatar.clone();
    let p = *p;
    ui.canvas(size, size).paint(move |paint| {
        draw_avatar_painter(paint, &avatar, size, ring, &p);
    });
}

fn draw_avatar_painter(
    p: &mut Painter<'_>,
    avatar: &Avatar,
    size: f32,
    ring: Color,
    palette: &Palette,
) {
    match avatar {
        Avatar::Agent => {
            let (a, b) = palette.agent_gradient();
            paint_gradient_circle(
                p,
                cpui::Rect::new(0.0, 0.0, size, size),
                size / 2.0,
                a,
                b,
                &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
            );
            let pad = size * 0.28;
            p.icon(
                IconName::Sparkle,
                cpui::Rect::new(pad, pad, size - pad * 2.0, size - pad * 2.0),
                Color::hex(0xf8f6ff),
            );
        }
        Avatar::Initials { initials, hue } | Avatar::Photo { initials, hue, .. } => {
            let (a, b, text_color) = palette.hue(*hue);
            paint_gradient_circle(
                p,
                cpui::Rect::new(0.0, 0.0, size, size),
                size / 2.0,
                a,
                b,
                &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
            );
            let text = if initials.zh.is_ascii() {
                initials.zh.as_str()
            } else {
                initials
                    .zh
                    .chars()
                    .next()
                    .map(|_| initials.zh.as_str())
                    .unwrap_or("?")
            };
            let font = Font::ui((size * 0.31).max(9.0)).weight(FontWeight::SEMIBOLD);
            paint_centered_text(p, font, text, size / 2.0, size / 2.0, text_color);
        }
        Avatar::Group { members } => {
            let circle = size * 0.56;
            let positions = [
                (0.0, size * 0.12),
                (size - circle, 0.0),
                ((size - circle) * 0.5, size - circle),
            ];
            for (idx, member) in members.iter().take(3).enumerate() {
                let (x, y) = positions[idx];
                let (a, b, text_color) = palette.hue(member.hue);
                let ring_rect = cpui::Rect::new(x - 1.5, y - 1.5, circle + 3.0, circle + 3.0);
                p.rounded(ring_rect, (circle + 3.0) / 2.0, ring);
                let rect = cpui::Rect::new(x, y, circle, circle);
                paint_gradient_circle(
                    p,
                    rect,
                    circle / 2.0,
                    a,
                    b,
                    &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
                );
                let text = member
                    .initials
                    .zh
                    .chars()
                    .next()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into());
                let font = Font::ui((circle * 0.38).max(7.0)).weight(FontWeight::SEMIBOLD);
                paint_centered_text(
                    p,
                    font,
                    &text,
                    x + circle / 2.0,
                    y + circle / 2.0,
                    text_color,
                );
            }
        }
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Conversation list
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn chat_list_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) {
        let lang = self.state.lang;
        let state = &mut self.state;
        let search = &mut self.ui.search;
        let mut select_chat: Option<String> = None;
        let mut filter_clicked: Option<Filter> = None;
        let mut clear_filters = false;
        let mut new_group_clicked = false;
        let focus_search = self.ui.focus_search;
        let mut focused_search = false;

        ui.column()
            .w(width)
            .h_fill()
            .bg(p.surface)
            .gap(0.0)
            .children(|ui| {
                // Header
                ui.column()
                    .w_fill()
                    .px(20.0)
                    .pt(18.0)
                    .pb(0.0)
                    .gap(0.0)
                    .children(|ui| {
                        ui.text(format_args!(
                            "{} · {}",
                            state.active_account().name.get(lang),
                            state.active_account().kind.get(lang)
                        ))
                        .text_size(10.0)
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(0.8)
                        .text_color(p.muted)
                        .truncate();
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(8.0)
                            .children(|ui| {
                                ui.text(t(lang, "messages"))
                                    .text_size(24.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                ui.row().gap(2.0).items_center().children(|ui| {
                                    if icon_tip_button(
                                        ui,
                                        IconName::Edit,
                                        t(lang, "new_chat_tip"),
                                        p,
                                    ) {
                                        new_group_clicked = true;
                                    }
                                    let _ = icon_tip_button(
                                        ui,
                                        IconName::Settings,
                                        t(lang, "list_menu_tip"),
                                        p,
                                    );
                                });
                            });
                    });

                // Search box
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(38.0)
                        .mx(16.0)
                        .mt(14.0)
                        .mb(8.0)
                        .px(11.0)
                        .gap(8.0)
                        .items_center()
                        .bg(p.surface2)
                        .rounded(11.0),
                )
                .children(|ui| {
                    ui.icon(IconName::Search).size(16.0).text_color(p.muted);
                    let search_resp = ui
                        .text_input(search)
                        .placeholder(t(lang, "search_placeholder"))
                        .unframed()
                        .w_fill()
                        .response();
                    if focus_search {
                        ui.focus(&search_resp);
                        focused_search = true;
                    }
                });
                state.search = search.clone();

                // Filter chips
                let unread = state.active_account().unread_total();
                let needs = state.active_account().pending_total();
                ui.row()
                    .w_fill()
                    .flex_wrap()
                    .gap_x(6.0)
                    .gap_y(6.0)
                    .px(18.0)
                    .pb(8.0)
                    .children(|ui| {
                        for (filter, key, count) in [
                            (Filter::All, "filter_all", 0),
                            (Filter::Unread, "filter_unread", unread),
                            (Filter::Needs, "filter_needs", needs),
                        ] {
                            let active = state.filter == filter;
                            if filter_chip(ui, t(lang, key), count, active, p) {
                                filter_clicked = Some(filter);
                            }
                        }
                    });

                if let Some(filter) = filter_clicked {
                    state.set_filter(filter);
                }

                let indices = state.visible_chat_indices();
                let search_needle = state.search.trim().to_lowercase();
                if indices.is_empty() {
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .justify_center()
                        .px(26.0)
                        .gap(10.0)
                        .children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(46.0, 46.0)
                                    .items_center()
                                    .justify_center()
                                    .rounded(14.0)
                                    .bg(p.surface2),
                            )
                            .children(|ui| {
                                ui.icon(IconName::Search).size(20.0).text_color(p.faint);
                            });
                            ui.text(t(lang, "empty_title"))
                                .text_size(14.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink);
                            ui.text(t(lang, "empty_desc"))
                                .text_size(12.0)
                                .text_color(p.muted)
                                .text_align(cpui::Align::Center);
                            if ui.button(t(lang, "clear_filters")).link().small().clicked() {
                                clear_filters = true;
                            }
                        });
                } else {
                    let active_chat = state.active_account().active_chat.clone();
                    ui.list(indices.len())
                        .row_height(72.0)
                        .fill()
                        .show(|ui, row| {
                            let chat = &state.active_account().chats[indices[row]];
                            let active = active_chat.as_deref() == Some(chat.id.as_str());
                            let hit_preview = if search_needle.is_empty() {
                                None
                            } else {
                                chat.messages.iter().find_map(|message| {
                                    let zh = message.plain_text(Lang::Zh)?;
                                    let en = message.plain_text(Lang::En)?;
                                    if zh.to_lowercase().contains(&search_needle)
                                        || en.to_lowercase().contains(&search_needle)
                                    {
                                        let text = if lang == Lang::Zh { zh } else { en };
                                        Some(format!("{}: {}", message.sender_name(lang), text))
                                    } else {
                                        None
                                    }
                                })
                            };
                            ui.container(Style::row().w_fill().px(8.0).py(2.0))
                                .children(|ui| {
                                    let row_bg = if active { p.accent_soft } else { p.surface };
                                    let hover_bg = if active { p.accent_soft } else { p.surface2 };
                                    let (_, resp) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .h(68.0)
                                                .px(10.0)
                                                .gap(11.0)
                                                .items_center()
                                                .bg(row_bg)
                                                .rounded(13.0),
                                        )
                                        .children_with_response(|ui| {
                                            let ring =
                                                if active { p.accent_soft } else { p.surface };
                                            draw_avatar(ui, &chat.avatar, 44.0, ring, p);
                                            ui.column().w_fill().gap(2.0).children(|ui| {
                                                ui.row().w_fill().items_center().gap(5.0).children(
                                                    |ui| {
                                                        ui.text(chat.display_name(lang))
                                                            .text_size(13.0)
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(if chat.muted {
                                                                p.muted
                                                            } else {
                                                                p.ink
                                                            })
                                                            .w_fill()
                                                            .truncate();
                                                        if chat.kind == ChatKind::Agent {
                                                            agent_badge(ui, lang, p);
                                                        }
                                                        if chat.muted {
                                                            ui.icon(IconName::BellOff)
                                                                .size(12.0)
                                                                .text_color(p.faint);
                                                        }
                                                        if chat.pinned {
                                                            ui.icon(IconName::Pin)
                                                                .size(12.0)
                                                                .text_color(p.faint);
                                                        }
                                                        ui.text(chat.time.get(lang))
                                                            .text_size(10.5)
                                                            .text_color(p.muted)
                                                            .tabular_nums(true);
                                                    },
                                                );
                                                ui.row().w_fill().items_center().gap(6.0).children(
                                                    |ui| {
                                                        if chat.kind == ChatKind::Agent {
                                                            ui.icon(IconName::Sparkle)
                                                                .size(12.0)
                                                                .text_color(p.agent);
                                                        }
                                                        ui.text(
                                                            hit_preview.as_deref().unwrap_or_else(
                                                                || chat.preview.get(lang),
                                                            ),
                                                        )
                                                        .text_size(12.0)
                                                        .text_color(p.muted)
                                                        .w_fill()
                                                        .truncate();
                                                        if chat.mentions > 0 {
                                                            mention_badge(ui, chat.mentions, p);
                                                        }
                                                        let pending = chat.pending_count();
                                                        if pending > 0 {
                                                            pending_badge(ui, lang, pending, p);
                                                        } else if chat.unread > 0 {
                                                            unread_badge(
                                                                ui,
                                                                chat.unread,
                                                                chat.muted,
                                                                p,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        });
                                    if resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if resp.clicked() {
                                        select_chat = Some(chat.id.clone());
                                    }
                                });
                        });
                }

                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                ui.row()
                    .w_fill()
                    .h(30.0)
                    .px(18.0)
                    .items_center()
                    .gap(6.0)
                    .children(|ui| {
                        ui.container(
                            Style::row()
                                .size(6.0, 6.0)
                                .rounded(3.0)
                                .bg(Color::hex(0x3faa86)),
                        );
                        ui.text(t(lang, "synced_all"))
                            .text_size(10.5)
                            .text_color(p.muted);
                        ui.container(Style::row().w_fill());
                        ui.text(t(lang, "just_now"))
                            .text_size(10.5)
                            .text_color(p.muted);
                    });
            });

        if focused_search {
            self.ui.focus_search = false;
        }
        if clear_filters {
            self.state.filter = Filter::All;
            self.state.search.clear();
            self.ui.search.clear();
        }
        if new_group_clicked {
            if self.state.active_account().real.is_some() {
                self.ui.group_open = true;
                self.ui.group_error = None;
            } else {
                ui.toast(t(lang, "group_real_only"));
            }
        }
        if let Some(chat_id) = select_chat {
            self.select_chat_ui(&chat_id);
        }
        let _ = compact;
    }
}

fn filter_chip(ui: &mut Ui<'_>, label: &str, count: u32, active: bool, p: &Palette) -> bool {
    let bg = if active { p.ink } else { p.surface };
    let fg = if active { p.surface } else { p.ink2 };
    let border = if active { p.ink } else { p.line };
    let count_bg = if active {
        p.ink.mix(p.surface, 0.18)
    } else {
        p.surface3
    };
    let count_fg = if active { p.surface } else { p.ink2 };
    let (_, resp) = ui
        .container(
            Style::row()
                .h(28.0)
                .px(11.0)
                .gap(5.0)
                .items_center()
                .bg(bg)
                .border(1.0, border)
                .rounded(999.0),
        )
        .children_with_response(|ui| {
            ui.text(label)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg);
            if count > 0 {
                ui.container(
                    Style::row()
                        .h(16.0)
                        .min_w(16.0)
                        .px(4.0)
                        .items_center()
                        .justify_center()
                        .bg(count_bg)
                        .rounded(99.0),
                )
                .children(|ui| {
                    ui.text(count)
                        .text_size(9.5)
                        .font_weight(FontWeight::BOLD)
                        .text_color(count_fg);
                });
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn agent_badge(ui: &mut Ui<'_>, lang: Lang, p: &Palette) {
    ui.container(
        Style::row()
            .h(15.0)
            .px(5.0)
            .items_center()
            .bg(p.agent_soft)
            .border(1.0, p.agent_line)
            .rounded(4.0),
    )
    .children(|ui| {
        ui.text(t(lang, "agent_label"))
            .text_size(8.0)
            .font_weight(FontWeight::BOLD)
            .letter_spacing(0.5)
            .text_color(p.agent_ink);
    });
}

fn unread_badge(ui: &mut Ui<'_>, unread: u32, muted: bool, p: &Palette) {
    let label = if unread > 99 {
        "99+".to_string()
    } else {
        unread.to_string()
    };
    let (bg, fg) = if muted {
        (p.surface3, p.muted)
    } else {
        (p.accent, p.on_accent)
    };
    ui.container(
        Style::row()
            .h(19.0)
            .min_w(19.0)
            .px(5.0)
            .items_center()
            .justify_center()
            .bg(bg)
            .rounded(99.0),
    )
    .children(|ui| {
        ui.text(label)
            .text_size(10.0)
            .font_weight(FontWeight::BOLD)
            .text_color(fg);
    });
}

fn mention_badge(ui: &mut Ui<'_>, mentions: u32, p: &Palette) {
    ui.container(
        Style::row()
            .h(19.0)
            .px(6.0)
            .items_center()
            .justify_center()
            .bg(p.accent_soft)
            .border(1.0, p.accent)
            .rounded(99.0),
    )
    .children(|ui| {
        ui.text(format!("@{mentions}"))
            .text_size(10.0)
            .font_weight(FontWeight::BOLD)
            .text_color(p.accent_strong);
    });
}

fn pending_badge(ui: &mut Ui<'_>, lang: Lang, count: u32, p: &Palette) {
    ui.container(
        Style::row()
            .h(19.0)
            .px(6.0)
            .items_center()
            .bg(p.amber_soft)
            .border(1.0, p.amber_line)
            .rounded(7.0),
    )
    .children(|ui| {
        ui.text(format!(
            "{} {}",
            if lang == Lang::Zh {
                "待确认"
            } else {
                "Review"
            },
            count
        ))
        .text_size(9.5)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.amber_ink);
    });
}

fn icon_tip_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(32.0, 32.0)
                .items_center()
                .justify_center()
                .rounded(9.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon).size(17.0).text_color(p.muted);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

fn mini_icon_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, p: &Palette, active: bool) -> bool {
    let bg = if active { p.accent_soft } else { p.paper };
    let (_, resp) = ui
        .container(
            Style::row()
                .size(24.0, 24.0)
                .items_center()
                .justify_center()
                .rounded(8.0)
                .bg(bg)
                .border(1.0, if active { p.accent } else { p.line }),
        )
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(13.0)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

// ──────────────────────────────────────────────────────────────────────────
// Chat pane
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn chat_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, compact: bool) {
        let lang = self.state.lang;
        self.request_missing_media();
        if let Some(path) = ui
            .file_dialog_result("attach-file")
            .and_then(|paths| paths.first().cloned())
        {
            self.handle_attachment_file(ui, path);
        }
        let Some(chat) = self.state.active_chat().cloned() else {
            ui.column()
                .w(Sizing::FILL)
                .h_fill()
                .bg(p.chat_bg)
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.text(t(lang, "no_active_chat")).text_color(p.muted);
                });
            return;
        };

        let mut draft = chat.draft.clone();
        let mut actions: Vec<MsgAction> = Vec::new();
        let mut toggle_panel = false;
        let chat_search_open = self.ui.chat_search_open;
        let mut chat_search = self.ui.chat_search.clone();
        let mut toggle_chat_search = false;
        let mut close_chat_search = false;
        let mut select_clicked = false;
        let mut cancel_selection = false;
        let mut forward_clicked = false;
        let selecting = self.ui.selecting;
        let selected_ids = self.ui.selected.clone();
        let mut toggle_select: Option<String> = None;
        let mut clear_reply = false;
        let mut submit = false;
        let mut mention: Option<String> = None;
        let mut append_emoji = false;
        let mut attach_clicked = false;
        let mut mic_clicked = false;
        let mut cancel_recording = false;
        let mut stop_recording = false;
        let recording = self.recorder.is_some();
        let record_secs = self
            .record_started
            .elapsed()
            .as_secs()
            .min(crate::audio::MAX_SECONDS as u64);
        let mut toast_note: Option<(String, IconName)> = None;
        let mut header_note: Option<&'static str> = None;
        let mut thread_note: Option<&'static str> = None;
        let mut panel_open = self.state.panel_open;
        let voice = self.ui.voice.clone();
        let reply_info = chat
            .reply_to
            .as_deref()
            .and_then(|id| chat.message(id))
            .map(|m| {
                (
                    m.sender.clone().unwrap_or_else(|| l("我", "Me")),
                    m.plain_text(lang)
                        .unwrap_or_else(|| t(lang, "reply_to").to_string()),
                )
            });
        let placeholder = if compact {
            t(lang, "composer_placeholder_short")
        } else {
            t(lang, "composer_placeholder")
        };
        let scope_label = if chat.kind == ChatKind::Agent || chat.id == "launch" {
            t(lang, "scope_agent")
        } else {
            t(lang, "scope_account")
        };
        let is_agent_chat = chat.kind == ChatKind::Agent;
        let active_account_name = self.state.active_account().name.get(lang).to_string();

        ui.column()
            .w(Sizing::FILL)
            .h_fill()
            .bg(p.chat_bg)
            .gap(0.0)
            .children(|ui| {
                // Header
                ui.row()
                    .w_fill()
                    .h(64.0)
                    .px(20.0)
                    .gap(11.0)
                    .items_center()
                    .bg(p.surface)
                    .children(|ui| {
                        let ring = p.surface;
                        draw_avatar(ui, &chat.avatar, 40.0, ring, p);
                        ui.column().w_fill().gap(1.0).children(|ui| {
                            ui.row().w_fill().items_center().gap(7.0).children(|ui| {
                                ui.text(chat.display_name(lang))
                                    .text_size(15.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                if is_agent_chat {
                                    agent_badge(ui, lang, p);
                                }
                            });
                            ui.text(chat.presence.get(lang))
                                .text_size(11.5)
                                .text_color(p.muted)
                                .truncate();
                        });
                        if icon_tip_button(ui, IconName::Search, t(lang, "search_placeholder"), p) {
                            toggle_chat_search = true;
                        }
                        if mini_header_select_button(ui, selecting, p, t(lang, "select_messages")) {
                            select_clicked = true;
                        }
                        if mini_header_panel_button(ui, panel_open, p, t(lang, "context")) {
                            toggle_panel = true;
                        }
                        if icon_tip_button(
                            ui,
                            IconName::More,
                            if lang == Lang::Zh { "更多" } else { "More" },
                            p,
                        ) {
                            header_note = Some("chat_more");
                        }
                    });
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));

                if chat_search_open {
                    ui.row()
                        .w_fill()
                        .px(20.0)
                        .py(8.0)
                        .gap(8.0)
                        .items_center()
                        .bg(p.surface)
                        .children(|ui| {
                            ui.icon(IconName::Search).size(15.0).text_color(p.muted);
                            ui.text_input(&mut chat_search)
                                .placeholder(t(lang, "search_placeholder"))
                                .unframed()
                                .small()
                                .w_fill();
                            if mini_icon_button(ui, IconName::Close, t(lang, "close"), p, false) {
                                close_chat_search = true;
                            }
                        });
                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                }

                // Thread work bar
                if let Some(thread) = &chat.thread {
                    let pending = chat.pending_count();
                    ui.row()
                        .w_fill()
                        .min_h(38.0)
                        .px(20.0)
                        .py(4.0)
                        .gap(10.0)
                        .items_center()
                        .bg(p.surface2)
                        .children(|ui| {
                            ui.icon(IconName::SquareCheck)
                                .size(15.0)
                                .text_color(p.accent_strong);
                            ui.text(t(lang, "thread_checklist"))
                                .text_size(11.5)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink);
                            let pct = if thread.total > 0 {
                                thread.progress as f32 / thread.total as f32
                            } else {
                                0.0
                            };
                            ui.canvas(54.0, 4.0).paint(move |paint| {
                                paint.rounded(
                                    cpui::Rect::new(0.0, 0.0, 54.0, 4.0),
                                    2.0,
                                    paint.theme().border_strong,
                                );
                                paint.rounded(
                                    cpui::Rect::new(0.0, 0.0, 54.0 * pct, 4.0),
                                    2.0,
                                    paint.theme().accent,
                                );
                            });
                            ui.text(format!("{} / {}", thread.progress, thread.total))
                                .text_size(11.0)
                                .text_color(p.muted);
                            if pending > 0 {
                                ui.container(
                                    Style::row()
                                        .h(24.0)
                                        .px(8.0)
                                        .gap(5.0)
                                        .items_center()
                                        .bg(p.amber_soft)
                                        .border(1.0, p.amber_line)
                                        .rounded(7.0),
                                )
                                .children(|ui| {
                                    ui.icon(IconName::Shield).size(13.0).text_color(p.amber_ink);
                                    ui.text(format!(
                                        "{} {}",
                                        if lang == Lang::Zh {
                                            "待你确认"
                                        } else {
                                            "Needs you"
                                        },
                                        pending
                                    ))
                                    .text_size(11.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.amber_ink);
                                });
                            } else {
                                ui.container(
                                    Style::row()
                                        .h(24.0)
                                        .px(8.0)
                                        .gap(5.0)
                                        .items_center()
                                        .bg(p.accent_soft)
                                        .rounded(7.0),
                                )
                                .children(|ui| {
                                    ui.icon(IconName::Check)
                                        .size(13.0)
                                        .text_color(p.accent_strong);
                                    ui.text(t(lang, "no_pending"))
                                        .text_size(11.0)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.accent_strong);
                                });
                            }
                            ui.container(Style::row().w_fill());
                            if !compact {
                                ui.text(format!(
                                    "{} {}",
                                    if lang == Lang::Zh { "截止" } else { "Due" },
                                    thread.due.get(lang)
                                ))
                                .text_size(11.0)
                                .text_color(p.muted);
                            }
                            if ui
                                .button(t(lang, "view_checklist"))
                                .link()
                                .small()
                                .clicked()
                            {
                                thread_note = Some("checklist");
                            }
                        });
                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                }

                // Messages
                let mut messages = chat.messages.clone();
                let searching = chat_search_open && !chat_search.trim().is_empty();
                if searching {
                    let needle = chat_search.trim().to_lowercase();
                    messages.retain(|message| match &message.kind {
                        MessageKind::Text { text } => {
                            text.zh.to_lowercase().contains(&needle)
                                || text.en.to_lowercase().contains(&needle)
                                || message
                                    .sender_name(Lang::Zh)
                                    .to_lowercase()
                                    .contains(&needle)
                                || message
                                    .sender_name(Lang::En)
                                    .to_lowercase()
                                    .contains(&needle)
                        }
                        MessageKind::File(card) => {
                            card.name.zh.to_lowercase().contains(&needle)
                                || card.name.en.to_lowercase().contains(&needle)
                        }
                        MessageKind::Image(card) => {
                            card.caption.zh.to_lowercase().contains(&needle)
                                || card.caption.en.to_lowercase().contains(&needle)
                        }
                        _ => false,
                    });
                }
                let is_demo = self.state.active_account().demo;
                let images = &self.ui.loaded_images;
                let scroll_requested = self.scroll_to_end;
                if searching && messages.is_empty() {
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .justify_center()
                        .gap(8.0)
                        .children(|ui| {
                            ui.icon(IconName::Search).size(22.0).text_color(p.faint);
                            ui.text(t(lang, "empty_title"))
                                .text_size(13.0)
                                .text_color(p.ink2);
                        });
                } else {
                    let list_response = ui
                        .list(messages.len())
                        .estimated_row_height(88.0)
                        .fill()
                        .show(|ui, row| {
                            message_row(
                                ui,
                                &messages,
                                row,
                                &chat,
                                p,
                                lang,
                                &voice,
                                images,
                                is_demo,
                                selecting,
                                selected_ids.iter().any(|id| id == &messages[row].id),
                                &mut toggle_select,
                                &mut actions,
                            );
                        });
                    if scroll_requested && !messages.is_empty() {
                        ui.scroll_to_row(&list_response, messages.len() - 1);
                    }
                }

                // Composer
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                ui.column()
                    .w_fill()
                    .px(20.0)
                    .pt(5.0)
                    .pb(3.0)
                    .gap(3.0)
                    .children(|ui| {
                        if selecting {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .min_h(50.0)
                                    .px(12.0)
                                    .gap(8.0)
                                    .items_center()
                                    .bg(p.surface2)
                                    .border(1.0, p.line)
                                    .rounded(14.0),
                            )
                            .children(|ui| {
                                ui.icon(IconName::SquareCheck)
                                    .size(16.0)
                                    .text_color(p.accent_strong);
                                ui.text(format!(
                                    "{} {}",
                                    t(lang, "selected_label"),
                                    selected_ids.len()
                                ))
                                .text_size(12.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink);
                                ui.container(Style::row().w_fill());
                                if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                    cancel_selection = true;
                                }
                                if ui
                                    .button(t(lang, "forward"))
                                    .primary()
                                    .small()
                                    .disabled(selected_ids.is_empty())
                                    .clicked()
                                {
                                    forward_clicked = true;
                                }
                            });
                        } else {
                            if recording {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .px(10.0)
                                        .py(6.0)
                                        .gap(8.0)
                                        .items_center()
                                        .bg(p.amber_soft)
                                        .border(1.0, p.amber_line)
                                        .rounded(10.0),
                                )
                                .children(|ui| {
                                    ui.container(
                                        Style::row().size(8.0, 8.0).rounded(4.0).bg(p.danger),
                                    );
                                    ui.text(format!(
                                        "{} {}:{:02}",
                                        t(lang, "recording"),
                                        record_secs / 60,
                                        record_secs % 60
                                    ))
                                    .text_size(11.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.amber_ink);
                                    ui.container(Style::row().w_fill());
                                    if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                        cancel_recording = true;
                                    }
                                    if ui
                                        .button(t(lang, "stop_recording"))
                                        .primary()
                                        .small()
                                        .clicked()
                                    {
                                        stop_recording = true;
                                    }
                                });
                            } else if let Some((sender, snippet)) = &reply_info {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .px(10.0)
                                        .py(5.0)
                                        .gap(7.0)
                                        .items_center()
                                        .bg(p.surface2)
                                        .rounded(10.0),
                                )
                                .children(|ui| {
                                    ui.container(
                                        Style::row().w(3.0).h(20.0).rounded(2.0).bg(p.accent),
                                    );
                                    ui.icon(IconName::Quote)
                                        .size(13.0)
                                        .text_color(p.accent_strong);
                                    ui.text(format!(
                                        "{} {}：{}",
                                        t(lang, "reply_to"),
                                        sender.get(lang),
                                        snippet
                                    ))
                                    .text_size(11.5)
                                    .text_color(p.ink2)
                                    .w_fill()
                                    .truncate();
                                    if mini_icon_button(
                                        ui,
                                        IconName::Close,
                                        t(lang, "cancel_reply"),
                                        p,
                                        false,
                                    ) {
                                        clear_reply = true;
                                    }
                                });
                            }

                            let send_disabled = draft.trim().is_empty();
                            let mut composer_sent = false;
                            let mut clicked_send = false;
                            {
                                let has_text = !send_disabled;
                                let mut result_sent = false;
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .min_h(46.0)
                                        .px(8.0)
                                        .py(4.0)
                                        .gap(4.0)
                                        .items_center()
                                        .bg(p.paper)
                                        .border(1.0, p.line)
                                        .rounded(16.0),
                                )
                                .focus_within(|s| s.border(1.0, p.accent))
                                .children(|ui| {
                                    if icon_tip_button(
                                        ui,
                                        IconName::Paperclip,
                                        t(lang, "attach_tip"),
                                        p,
                                    ) {
                                        attach_clicked = true;
                                    }
                                    let submitted = ui
                                        .text_input(&mut draft)
                                        .placeholder(placeholder)
                                        .unframed()
                                        .w_fill()
                                        .submitted();
                                    if submitted && has_text {
                                        result_sent = true;
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::AtSign,
                                        t(lang, "mention_tip"),
                                        p,
                                    ) {
                                        mention = Some(
                                            if is_agent_chat || chat.kind == ChatKind::Group {
                                                if lang == Lang::Zh {
                                                    "@小岚 ".into()
                                                } else {
                                                    "@Xiaolan ".into()
                                                }
                                            } else {
                                                format!("@{} ", chat.name.get(lang))
                                            },
                                        );
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::Sparkle,
                                        t(lang, "agent_tip"),
                                        p,
                                    ) {
                                        mention = Some(if lang == Lang::Zh {
                                            "@小岚 ".into()
                                        } else {
                                            "@Xiaolan ".into()
                                        });
                                    }
                                    if icon_tip_button(ui, IconName::Smile, t(lang, "emoji_tip"), p)
                                    {
                                        append_emoji = true;
                                    }
                                    if icon_tip_button(ui, IconName::Mic, t(lang, "mic_tip"), p) {
                                        mic_clicked = true;
                                    }
                                    if ui
                                        .button(t(lang, "send_tip"))
                                        .primary()
                                        .icon(IconName::ArrowUp)
                                        .icon_only()
                                        .small()
                                        .disabled(send_disabled)
                                        .tooltip(t(lang, "send_tip"))
                                        .clicked()
                                    {
                                        clicked_send = true;
                                    }
                                });
                                composer_sent = result_sent || clicked_send;
                            }
                            if composer_sent {
                                submit = true;
                            }

                            ui.row()
                                .w_fill()
                                .items_center()
                                .justify_between()
                                .gap(12.0)
                                .px(2.0)
                                .children(|ui| {
                                    ui.text(format!(
                                        "Enter {} · Shift+Enter {} · @ {}",
                                        t(lang, "hint_send"),
                                        t(lang, "hint_newline"),
                                        t(lang, "hint_mention")
                                    ))
                                    .text_size(10.0)
                                    .text_color(p.faint)
                                    .truncate();
                                    ui.row().gap(4.0).items_center().children(|ui| {
                                        ui.icon(IconName::Shield)
                                            .size(12.0)
                                            .text_color(p.accent_strong);
                                        ui.text(format!(
                                            "{} · {}",
                                            scope_label, active_account_name
                                        ))
                                        .text_size(10.0)
                                        .text_color(p.faint)
                                        .truncate();
                                    });
                                });
                        }
                    });
            });

        if close_chat_search {
            self.ui.chat_search_open = false;
            self.ui.chat_search.clear();
        } else {
            self.ui.chat_search = chat_search;
            if toggle_chat_search {
                self.ui.chat_search_open = !self.ui.chat_search_open;
                if !self.ui.chat_search_open {
                    self.ui.chat_search.clear();
                }
            }
        }
        if attach_clicked {
            ui.show_file_dialog(
                "attach-file",
                FileDialog::open_file().title(t(lang, "attach_tip")),
            );
        }
        if mic_clicked {
            self.toggle_recording(ui);
        }
        if cancel_recording {
            self.cancel_recording();
        }
        if stop_recording {
            self.stop_recording(ui);
        }
        // Apply side effects outside the layout closures.
        if let Some(text) = mention {
            draft.push_str(&text);
            if self.state.active_chat().is_some_and(|c| c.draft != draft) {
                self.state.set_draft(draft.clone());
            }
        }
        if append_emoji {
            draft.push_str(" 🙂");
            if self.state.active_chat().is_some_and(|c| c.draft != draft) {
                self.state.set_draft(draft.clone());
            }
        }
        if clear_reply {
            self.state.clear_reply();
        }
        match header_note {
            Some("chat_search") => {
                ui.toast(t(lang, "search_placeholder"));
            }
            Some("chat_more") => {
                ui.toast(t(lang, "about"));
            }
            _ => {}
        }
        if thread_note.is_some() {
            ui.toast(t(lang, "checklist_toast"));
        }
        if let Some((msg, icon)) = toast_note {
            ui.toast(msg).icon(icon);
        }
        if toggle_panel {
            self.state.panel_open = !panel_open;
            panel_open = !panel_open;
            let _ = panel_open;
        }

        if self.scroll_to_end
            && !self
                .state
                .active_chat()
                .is_some_and(|c| c.messages.is_empty())
        {
            self.scroll_to_end = false;
        }
        for action in actions {
            self.apply_message_action(ui, p, action);
        }

        if let Some(id) = toggle_select {
            self.toggle_selected(&id);
        }
        if select_clicked {
            self.toggle_select_mode();
        }
        if cancel_selection {
            self.cancel_selection();
        }
        if forward_clicked {
            if self.ui.selected.is_empty() {
                ui.toast(t(lang, "no_selection"));
            } else {
                self.ui.forward_open = true;
            }
        }
        if submit && !draft.trim().is_empty() {
            self.submit_current(ui, &draft);
        } else if self.state.active_chat().is_some_and(|c| c.draft != draft) {
            self.state.set_draft(draft);
        }
    }
}

fn mini_header_panel_button(ui: &mut Ui<'_>, active: bool, p: &Palette, label: &str) -> bool {
    let bg = if active { p.accent_soft } else { p.surface };
    let (_, resp) = ui
        .container(
            Style::row()
                .h(32.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(9.0)
                .bg(bg),
        )
        .children_with_response(|ui| {
            ui.icon(IconName::PanelRight)
                .size(17.0)
                .text_color(if active { p.accent_strong } else { p.muted });
            ui.text(label)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn mini_header_select_button(ui: &mut Ui<'_>, active: bool, p: &Palette, tip: &str) -> bool {
    let bg = if active { p.accent_soft } else { p.surface };
    let (_, resp) = ui
        .container(
            Style::row()
                .size(32.0, 32.0)
                .items_center()
                .justify_center()
                .rounded(9.0)
                .bg(bg),
        )
        .children_with_response(|ui| {
            ui.icon(IconName::SquareCheck)
                .size(17.0)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

// ──────────────────────────────────────────────────────────────────────────
// Timeline
// ──────────────────────────────────────────────────────────────────────────

fn reaction_icon(kind: ReactionKind) -> IconName {
    match kind {
        ReactionKind::Like => IconName::ThumbsUp,
        ReactionKind::Love => IconName::Heart,
        ReactionKind::Star => IconName::Star,
        ReactionKind::Check => IconName::Check,
        ReactionKind::Smile => IconName::Smile,
        ReactionKind::Eye => IconName::Eye,
    }
}

fn message_row(
    ui: &mut Ui<'_>,
    messages: &[Message],
    index: usize,
    chat: &Chat,
    p: &Palette,
    lang: Lang,
    voice: &VoiceUi,
    images: &HashMap<String, Bitmap>,
    is_demo: bool,
    selecting: bool,
    selected: bool,
    toggle_select: &mut Option<String>,
    actions: &mut Vec<MsgAction>,
) {
    let message = &messages[index];
    match &message.kind {
        MessageKind::Divider { label } => {
            ui.row().w_fill().py(6.0).justify_center().children(|ui| {
                ui.container(
                    Style::row()
                        .h(24.0)
                        .px(10.0)
                        .items_center()
                        .bg(p.surface.mix(p.chat_bg, 0.25))
                        .border(1.0, p.line)
                        .rounded(99.0),
                )
                .children(|ui| {
                    ui.text(label.get(lang)).text_size(10.5).text_color(p.muted);
                });
            });
            return;
        }
        MessageKind::Recalled => {
            let name = if message.from == Sender::Me {
                t(lang, "you").to_string()
            } else {
                message.sender_name(lang).to_string()
            };
            let label = match lang {
                Lang::Zh => format!("{name} 撤回了一条消息"),
                Lang::En => format!("{name} recalled a message"),
            };
            ui.row().w_fill().py(6.0).justify_center().children(|ui| {
                ui.container(
                    Style::row()
                        .h(24.0)
                        .px(10.0)
                        .items_center()
                        .bg(p.surface.mix(p.chat_bg, 0.34))
                        .border(1.0, p.line)
                        .rounded(99.0),
                )
                .children(|ui| {
                    ui.text(label).text_size(10.5).text_color(p.muted);
                });
            });
            return;
        }
        _ => {}
    }

    let is_me = message.from == Sender::Me;
    let is_agent = message.from == Sender::Agent;
    let wide = matches!(message.kind, MessageKind::Run(_) | MessageKind::Approval(_));
    let picker_open = chat.picker_for.as_deref() == Some(message.id.as_str());
    let allow_react = (is_demo || is_me) && !selecting;

    if is_me {
        ui.container(
            Style::row()
                .w_fill()
                .px(20.0)
                .py(4.0)
                .justify_end()
                .gap(8.0)
                .items_start(),
        )
        .children(|ui| {
            if selecting {
                ui.container(Style::row().pt(21.0)).children(|ui| {
                    if select_mark(ui, selected, p) {
                        *toggle_select = Some(message.id.clone());
                    }
                });
            }
            let hover_prev = ui.local("msg-hover", || false);
            let (_, body) = ui
                .container(Style::column().items_end().max_w(520.0).gap(0.0))
                .children_with_response(|ui| {
                    let target = if (hover_prev || picker_open) && !selecting {
                        1.0
                    } else {
                        0.0
                    };
                    let anim = ui.animate_with("msg-actions", target, action_motion());
                    message_bubble(ui, messages, index, p, lang, voice, images, actions);
                    if !wide {
                        message_extras(
                            ui,
                            message,
                            p,
                            lang,
                            true,
                            picker_open,
                            allow_react,
                            hover_prev,
                            anim,
                            actions,
                        );
                    }
                });
            let hovered = body.hovered();
            if hover_prev != hovered {
                ui.local_mut("msg-hover", || false, |v| *v = hovered);
                ui.request_repaint();
            }
        });
    } else {
        ui.row()
            .w_fill()
            .px(20.0)
            .py(4.0)
            .gap(8.0)
            .items_start()
            .children(|ui| {
                if selecting {
                    ui.container(Style::row().pt(21.0)).children(|ui| {
                        if select_mark(ui, selected, p) {
                            *toggle_select = Some(message.id.clone());
                        }
                    });
                }
                let ring = p.chat_bg;
                ui.container(Style::row().pt(20.0)).children(|ui| {
                    let avatar = match message.from {
                        Sender::Agent => Avatar::Agent,
                        _ => Avatar::Initials {
                            initials: message
                                .sender
                                .clone()
                                .map(|s| {
                                    L::new(
                                        s.zh.chars()
                                            .next()
                                            .map(|c| c.to_string())
                                            .unwrap_or_default(),
                                        s.en.chars()
                                            .next()
                                            .map(|c| c.to_string())
                                            .unwrap_or_default(),
                                    )
                                })
                                .unwrap_or_else(|| l("?", "?")),
                            hue: message.hue,
                        },
                    };
                    draw_avatar(ui, &avatar, 30.0, ring, p);
                });
                let hover_prev = ui.local("msg-hover", || false);
                let (_, body) = ui
                    .container(
                        Style::column()
                            .max_w(if wide { 580.0 } else { 520.0 })
                            .w_fill()
                            .items_start()
                            .gap(0.0),
                    )
                    .children_with_response(|ui| {
                        let target = if (hover_prev || picker_open) && !selecting {
                            1.0
                        } else {
                            0.0
                        };
                        let anim = ui.animate_with("msg-actions", target, action_motion());
                        if is_agent {
                            ui.row()
                                .h(18.0)
                                .items_center()
                                .gap(5.0)
                                .mx(4.0)
                                .children(|ui| {
                                    ui.text(message.sender_name(lang))
                                        .text_size(11.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.agent_ink);
                                    agent_badge(ui, lang, p);
                                    ui.text(&message.time).text_size(11.0).text_color(p.muted);
                                });
                        } else if let Some(sender) = &message.sender {
                            ui.row()
                                .h(19.0)
                                .items_center()
                                .gap(5.0)
                                .mx(4.0)
                                .children(|ui| {
                                    ui.text(sender.get(lang))
                                        .text_size(11.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.sender_color(&message.id));
                                });
                        }
                        message_bubble(ui, messages, index, p, lang, voice, images, actions);
                        if !wide && !is_agent {
                            message_extras(
                                ui,
                                message,
                                p,
                                lang,
                                false,
                                picker_open,
                                allow_react,
                                hover_prev,
                                anim,
                                actions,
                            );
                        }
                    });
                let hovered = body.hovered();
                if hover_prev != hovered {
                    ui.local_mut("msg-hover", || false, |v| *v = hovered);
                    ui.request_repaint();
                }
            });
    }
}

fn action_motion() -> cpui::Motion {
    // Brief, restrained fade for the per-message action row.
    cpui::Motion::new(0.12).cubic_bezier(0.2, 0.0, 0.0, 1.0)
}

fn select_mark(ui: &mut Ui<'_>, selected: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(22.0, 22.0)
                .items_center()
                .justify_center()
                .rounded(11.0)
                .bg(if selected { p.accent } else { p.paper })
                .border(1.0, if selected { p.accent } else { p.line_strong }),
        )
        .children_with_response(|ui| {
            if selected {
                ui.icon(IconName::Check).size(13.0).text_color(p.on_accent);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn bubble_style(me: bool, p: &Palette) -> Style {
    if me {
        Style::column()
            .bg(p.mine)
            .border(1.0, p.mine_line)
            .rounded(16.0)
            .rounded_tr(5.0)
    } else {
        Style::column()
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(16.0)
            .rounded_tl(5.0)
    }
}

fn message_bubble(
    ui: &mut Ui<'_>,
    messages: &[Message],
    index: usize,
    p: &Palette,
    lang: Lang,
    voice: &VoiceUi,
    images: &HashMap<String, Bitmap>,
    actions: &mut Vec<MsgAction>,
) {
    let message = &messages[index];
    let _ = index;
    let is_me = message.from == Sender::Me;
    match &message.kind {
        MessageKind::Text { text } => {
            let mut style = bubble_style(is_me, p)
                .px(12.0)
                .pt(8.0)
                .pb(6.0)
                .gap(4.0)
                .max_w(500.0);
            if message.quote.is_some() {
                style = style.gap(0.0);
            }
            ui.container(style).children(|ui| {
                if let Some(quote) = &message.quote {
                    ui.container(
                        Style::row()
                            .self_stretch()
                            .max_w(470.0)
                            .gap(0.0)
                            .bg(p.quote_bg)
                            .rounded(6.0)
                            .mb(6.0)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w(3.0).h(36.0).bg(p.accent));
                        ui.column()
                            .px(8.0)
                            .py(4.0)
                            .gap(0.0)
                            .max_w(420.0)
                            .children(|ui| {
                                ui.text(quote.sender.get(lang))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_strong)
                                    .truncate();
                                ui.text(quote.text.get(lang))
                                    .text_size(11.5)
                                    .text_color(p.ink2)
                                    .truncate();
                            });
                    });
                }
                ui.text(text.get(lang))
                    .text_size(13.5)
                    .text_color(p.ink)
                    .selectable();
                if !(message.from == Sender::Agent) {
                    ui.row().self_end().items_center().gap(4.0).children(|ui| {
                        ui.text(&message.time)
                            .text_size(10.0)
                            .text_color(p.muted)
                            .tabular_nums(true);
                        if is_me {
                            let read = message.status == Some(MessageStatus::Read);
                            ui.icon(IconName::Check).size(12.0).text_color(if read {
                                p.accent_strong
                            } else {
                                p.muted
                            });
                            ui.icon(IconName::Check).size(12.0).text_color(if read {
                                p.accent_strong
                            } else {
                                p.muted
                            });
                        }
                    });
                }
            });
        }
        MessageKind::Run(card) => {
            let title = card.title.get(lang).to_string();
            let summary = card.summary.get(lang).to_string();
            let stat = card.stat.get(lang).to_string();
            let chips: Vec<String> = card.chips.iter().map(|c| c.get(lang).to_string()).collect();
            let artifact = card.artifact.clone();
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(p.agent_wash)
                    .border(1.0, p.agent_line)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(p.agent_soft)
                            .border(1.0, p.agent_line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Sparkle)
                            .size(17.0)
                            .text_color(p.agent_ink);
                    });
                    ui.column().w_fill().gap(1.0).children(|ui| {
                        ui.text(t(lang, "agent_run"))
                            .text_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(0.9)
                            .text_color(p.agent_ink);
                        ui.text(title)
                            .text_size(14.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate();
                    });
                    ui.container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .gap(4.0)
                            .items_center()
                            .bg(p.accent_soft)
                            .rounded(99.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Check)
                            .size(12.0)
                            .text_color(p.accent_strong);
                        ui.text(t(lang, "run_done"))
                            .text_size(10.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_strong);
                    });
                });
                ui.text(summary).text_size(12.5).text_color(p.ink2);
                if !chips.is_empty() {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(6.0)
                        .gap_y(6.0)
                        .children(|ui| {
                            for chip in &chips {
                                ui.container(
                                    Style::row()
                                        .h(24.0)
                                        .px(8.0)
                                        .items_center()
                                        .bg(p.paper)
                                        .border(1.0, p.agent_line)
                                        .rounded(7.0),
                                )
                                .children(|ui| {
                                    ui.text(chip)
                                        .text_size(10.5)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.ink2);
                                });
                            }
                        });
                }
                if let Some(artifact) = artifact {
                    let name = artifact.name.get(lang).to_string();
                    let glyph_bg = match artifact.glyph {
                        FileGlyph::Green => p.accent_soft,
                        FileGlyph::Gold => p.amber_soft,
                        FileGlyph::Violet => p.agent_soft,
                    };
                    let glyph_fg = match artifact.glyph {
                        FileGlyph::Green => p.accent_strong,
                        FileGlyph::Gold => p.amber_ink,
                        FileGlyph::Violet => p.agent_ink,
                    };
                    let icon = match artifact.glyph {
                        FileGlyph::Green => IconName::Table,
                        FileGlyph::Gold => IconName::Image,
                        FileGlyph::Violet => IconName::FileText,
                    };
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .h(50.0)
                                .px(9.0)
                                .gap(10.0)
                                .items_center()
                                .bg(p.paper)
                                .border(1.0, p.line)
                                .rounded(11.0),
                        )
                        .children_with_response(|ui| {
                            ui.container(
                                Style::row()
                                    .size(32.0, 32.0)
                                    .items_center()
                                    .justify_center()
                                    .bg(glyph_bg)
                                    .rounded(9.0),
                            )
                            .children(|ui| {
                                ui.icon(icon).size(16.0).text_color(glyph_fg);
                            });
                            ui.column().w_fill().gap(1.0).children(|ui| {
                                ui.text(&name)
                                    .text_size(12.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                ui.text(artifact.meta.get(lang))
                                    .text_size(10.5)
                                    .text_color(p.muted)
                                    .truncate();
                            });
                            ui.text(if lang == Lang::Zh { "查看" } else { "Open" })
                                .text_size(11.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.muted);
                            ui.icon(IconName::ArrowUpRight)
                                .size(13.0)
                                .text_color(p.muted);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        actions.push(MsgAction::Artifact(name));
                    }
                }
                ui.text(stat).text_size(10.5).text_color(p.muted);
            });
        }
        MessageKind::Approval(card) => {
            let pending = card.state == ApprovalState::Pending;
            let approved = card.state == ApprovalState::Approved;
            let title_key = if pending || approved {
                "approval_title"
            } else {
                "approval_title_denied"
            };
            let kicker_key = if pending {
                "waiting_approval"
            } else if approved {
                "approved_title"
            } else {
                "denied_title"
            };
            let pill_text = if pending {
                t(lang, "waiting_approval")
            } else if approved {
                t(lang, "approved_title")
            } else {
                t(lang, "denied_title")
            };
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(p.amber_wash)
                    .border(1.0, p.amber_line)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(p.amber_soft)
                            .border(1.0, p.amber_line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Shield).size(17.0).text_color(p.amber_ink);
                    });
                    ui.column().w_fill().gap(1.0).children(|ui| {
                        ui.text(t(lang, kicker_key))
                            .text_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(0.8)
                            .text_color(p.amber_ink);
                        ui.text(t(lang, title_key))
                            .text_size(14.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate();
                    });
                    ui.container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .items_center()
                            .bg(if pending { p.paper } else { p.surface2 })
                            .border(1.0, if pending { p.amber_line } else { p.line })
                            .rounded(99.0),
                    )
                    .children(|ui| {
                        ui.text(pill_text)
                            .text_size(10.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if pending { p.amber_ink } else { p.muted });
                    });
                });
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(10.0)
                        .gap(3.0)
                        .bg(p.paper)
                        .border(1.0, p.amber_line)
                        .rounded(11.0),
                )
                .children(|ui| {
                    ui.text(t(lang, "request_action"))
                        .text_size(9.5)
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(0.55)
                        .text_color(p.muted);
                    ui.text(card.action.get(lang))
                        .text_size(12.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink);
                    ui.text(card.scope.get(lang))
                        .text_size(11.0)
                        .text_color(p.muted);
                });
                if pending {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(8.0)
                        .gap_y(6.0)
                        .items_center()
                        .children(|ui| {
                            if ui.button(t(lang, "approve")).primary().small().clicked() {
                                actions.push(MsgAction::Approve(message.id.clone()));
                            }
                            if ui.button(t(lang, "deny")).ghost().small().clicked() {
                                actions.push(MsgAction::Deny(message.id.clone()));
                            }
                            ui.container(Style::row().w_fill());
                            ui.icon(IconName::Shield).size(12.0).text_color(p.muted);
                            ui.text(t(lang, "approval_note"))
                                .text_size(10.5)
                                .text_color(p.muted);
                        });
                } else {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .items_center()
                            .gap(7.0)
                            .pt(8.0)
                            .border(1.0, p.amber_line)
                            .rounded_t(0.0),
                    )
                    .children(|ui| {
                        ui.icon(if approved {
                            IconName::Check
                        } else {
                            IconName::Close
                        })
                        .size(14.0)
                        .text_color(if approved {
                            p.accent_strong
                        } else {
                            p.muted
                        });
                        ui.text(t(
                            lang,
                            if approved {
                                "approved_body"
                            } else {
                                "denied_body"
                            },
                        ))
                        .text_size(11.5)
                        .text_color(p.ink2);
                    });
                }
            });
        }
        MessageKind::Image(card) => {
            let style = bubble_style(is_me, p).p(5.0).pb(6.0).w(346.0);
            ui.container(style).children(|ui| {
                ui.container(
                    Style::column()
                        .w(336.0)
                        .h(if matches!(card.source, ImageSource::DemoLanding) {
                            198.0
                        } else {
                            150.0
                        })
                        .rounded(11.0)
                        .overflow_hidden()
                        .border(1.0, p.line),
                )
                .children(|ui| {
                    let shown = if let Some(bitmap) = images.get(&message.id) {
                        ui.image(bitmap).size(336.0, 198.0);
                        true
                    } else {
                        false
                    };
                    if !shown {
                        match &card.source {
                            ImageSource::DemoLanding => {
                                paint_landing_canvas(ui);
                            }
                            ImageSource::Remote(_) => {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h_fill()
                                        .items_center()
                                        .justify_center()
                                        .bg(p.surface2),
                                )
                                .children(|ui| {
                                    ui.icon(IconName::Image).size(28.0).text_color(p.faint);
                                });
                            }
                            ImageSource::File(_) | ImageSource::Unavailable => {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h_fill()
                                        .items_center()
                                        .justify_center()
                                        .bg(p.surface2),
                                )
                                .children(|ui| {
                                    ui.text(t(lang, "image_placeholder"))
                                        .text_size(12.0)
                                        .text_color(p.muted);
                                });
                            }
                        }
                    }
                });
                ui.column()
                    .w_fill()
                    .px(7.0)
                    .pt(7.0)
                    .gap(2.0)
                    .children(|ui| {
                        ui.text(card.caption.get(lang))
                            .text_size(12.5)
                            .text_color(p.ink);
                        ui.row().w_fill().justify_end().children(|ui| {
                            ui.text(&message.time).text_size(10.0).text_color(p.muted);
                        });
                    });
            });
        }
        MessageKind::File(card) => {
            let source = card.source.clone();
            let (_, resp) = ui
                .container(bubble_style(is_me, p).w(318.0).p(10.0).gap(4.0))
                .children_with_response(|ui| {
                    ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .size(38.0, 38.0)
                                .items_center()
                                .justify_center()
                                .bg(p.amber_soft)
                                .border(1.0, p.amber_line)
                                .rounded(10.0),
                        )
                        .children(|ui| {
                            ui.icon(IconName::FileText)
                                .size(18.0)
                                .text_color(p.amber_ink);
                        });
                        ui.column().w_fill().gap(1.0).children(|ui| {
                            ui.text(card.name.get(lang))
                                .text_size(12.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .truncate();
                            let hint = match &source {
                                FileSource::Local(path) if path.exists() => {
                                    pick(lang, "点击打开", "Click to open")
                                }
                                FileSource::Remote { .. } => {
                                    pick(lang, "点击下载并打开", "Click to download and open")
                                }
                                _ => pick(lang, "文件不可用", "File unavailable"),
                            };
                            ui.text(format!("{} · {}", card.size.get(lang), hint))
                                .text_size(10.0)
                                .text_color(p.muted)
                                .truncate();
                        });
                        ui.icon(IconName::ArrowUpRight)
                            .size(14.0)
                            .text_color(p.muted);
                    });
                    ui.row().w_fill().justify_end().children(|ui| {
                        ui.text(&message.time).text_size(10.0).text_color(p.muted);
                    });
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                actions.push(MsgAction::OpenFile(message.id.clone()));
            }
        }
        MessageKind::Voice(card) => {
            let playing = voice.playing(&message.id);
            let progress = voice.progress(&message.id, card.duration_secs);
            let played_bars = (progress * card.waveform.len() as f32).ceil() as usize;
            let current =
                (progress * card.duration_secs as f32).min(card.duration_secs as f32) as u32;
            let waveform = card.waveform.clone();
            let duration = card.duration_secs;
            let msg_id = message.id.clone();
            ui.container(bubble_style(is_me, p).px(12.0).pt(8.0).pb(6.0).gap(2.0))
                .children(|ui| {
                    ui.row().gap(9.0).items_center().children(|ui| {
                        let (_, play_resp) = ui
                            .container(
                                Style::row()
                                    .size(34.0, 34.0)
                                    .items_center()
                                    .justify_center()
                                    .bg(p.accent)
                                    .rounded(17.0),
                            )
                            .children_with_response(|ui| {
                                ui.icon(if playing {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                })
                                .size(15.0)
                                .text_color(p.on_accent);
                            });
                        if play_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if play_resp.clicked() {
                            actions.push(MsgAction::Voice(msg_id.clone(), duration));
                        }
                        ui.canvas(136.0, 30.0).paint(move |paint| {
                            let (w, h) = paint.size();
                            let n = waveform.len().max(1);
                            let gap = 2.0;
                            let bar = ((w - gap * (n as f32 - 1.0)) / n as f32).max(1.5);
                            for (i, level) in waveform.iter().enumerate() {
                                let bh = (level.clamp(0.15, 1.0) * h).max(4.0);
                                let x = i as f32 * (bar + gap);
                                let color = if i < played_bars {
                                    paint.theme().accent
                                } else {
                                    paint.theme().border_strong
                                };
                                paint.rounded(
                                    cpui::Rect::new(x, (h - bh) / 2.0, bar, bh),
                                    bar / 2.0,
                                    color,
                                );
                            }
                        });
                        ui.text(format!(
                            "{}:{:02} / {}:{:02}",
                            current / 60,
                            current % 60,
                            duration / 60,
                            duration % 60
                        ))
                        .text_size(10.5)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    });
                    ui.row().self_end().children(|ui| {
                        ui.text(&message.time).text_size(10.0).text_color(p.muted);
                    });
                });
        }
        MessageKind::Divider { .. } | MessageKind::Recalled => {}
    }
}

fn message_extras(
    ui: &mut Ui<'_>,
    message: &Message,
    p: &Palette,
    lang: Lang,
    align_end: bool,
    picker_open: bool,
    allow_react: bool,
    hovered: bool,
    anim: f32,
    actions: &mut Vec<MsgAction>,
) {
    let row_style = if align_end {
        Style::row().w_fill().justify_end()
    } else {
        Style::row().w_fill()
    };
    let show_actions = (hovered || picker_open) && anim > 0.02;
    ui.container(
        row_style
            .flex_wrap()
            .gap_x(5.0)
            .gap_y(4.0)
            .items_center()
            .pt(5.0)
            .px(2.0)
            .min_h(29.0),
    )
    .children(|ui| {
        // Reaction chips are part of the message and stay visible. The action
        // icons (react / reply / copy / recall) fade in only while hovered.
        for reaction in &message.reactions {
            let mine = reaction.mine;
            let kind = reaction.kind;
            let icon = reaction_icon(kind);
            let (_, resp) = ui
                .container(
                    Style::row()
                        .h(24.0)
                        .px(8.0)
                        .gap(4.0)
                        .items_center()
                        .bg(if mine { p.accent_soft } else { p.paper })
                        .border(1.0, if mine { p.accent } else { p.line })
                        .rounded(99.0),
                )
                .children_with_response(|ui| {
                    ui.icon(icon).size(13.0).text_color(if mine {
                        p.accent_strong
                    } else {
                        p.ink2
                    });
                    ui.text(reaction.count)
                        .text_size(10.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if mine { p.accent_strong } else { p.ink2 });
                });
            if resp.hovered() && allow_react {
                ui.set_cursor(CursorIcon::Pointer);
            }
            ui.tooltip(&resp, kind.label(lang));
            if resp.clicked() && allow_react {
                actions.push(MsgAction::React(message.id.clone(), kind));
            }
        }

        if show_actions {
            ui.container(
                Style::row()
                    .gap(5.0)
                    .items_center()
                    .opacity(anim.clamp(0.0, 1.0)),
            )
            .children(|ui| {
                if allow_react
                    && mini_icon_button(
                        ui,
                        IconName::Smile,
                        t(lang, "add_reaction"),
                        p,
                        picker_open,
                    )
                {
                    actions.push(MsgAction::Picker(message.id.clone()));
                }
                let can_react_block =
                    !matches!(message.kind, MessageKind::Run(_) | MessageKind::Approval(_));
                if can_react_block
                    && mini_icon_button(ui, IconName::Quote, t(lang, "reply_tip"), p, false)
                {
                    actions.push(MsgAction::Reply(message.id.clone()));
                }
                if !matches!(
                    message.kind,
                    MessageKind::Run(_) | MessageKind::Approval(_) | MessageKind::Recalled
                ) && mini_icon_button(ui, IconName::Copy, t(lang, "copy_tip"), p, false)
                {
                    actions.push(MsgAction::Copy(message.id.clone()));
                }
                if message.from == Sender::Me
                    && mini_icon_button(ui, IconName::Undo, t(lang, "recall_tip"), p, false)
                {
                    actions.push(MsgAction::Recall(message.id.clone()));
                }
            });
        }
    });

    if picker_open && allow_react {
        ui.container(
            if align_end {
                Style::row().w_fill().justify_end()
            } else {
                Style::row().w_fill()
            }
            .pt(4.0),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .h(34.0)
                    .px(6.0)
                    .gap(2.0)
                    .items_center()
                    .bg(p.paper)
                    .border(1.0, p.line)
                    .rounded(12.0),
            )
            .children(|ui| {
                for kind in ReactionKind::ALL {
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .size(28.0, 28.0)
                                .items_center()
                                .justify_center()
                                .rounded(8.0),
                        )
                        .children_with_response(|ui| {
                            ui.icon(reaction_icon(kind)).size(15.0).text_color(p.ink2);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&resp, kind.label(lang));
                    if resp.clicked() {
                        actions.push(MsgAction::React(message.id.clone(), kind));
                    }
                }
            });
        });
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Context / work panel
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn context_panel(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) {
        let lang = self.state.lang;
        let Some(chat) = self.state.active_chat().cloned() else {
            return;
        };
        let is_work = chat.id == "launch";
        let mut tab = self.state.panel_tab;
        let mut close = false;
        let mut artifact_clicked: Option<String> = None;
        let mut edit_context = false;
        let approval_state = chat.messages.iter().find_map(|m| match &m.kind {
            MessageKind::Approval(card) => Some(card.state),
            _ => None,
        });
        if self.ui.remark_for.as_deref() != Some(chat.id.as_str()) {
            self.ui.remark_for = Some(chat.id.clone());
            self.ui.remark_input = chat
                .remark
                .as_ref()
                .map(|r| r.get(lang).to_string())
                .unwrap_or_default();
        }
        let mut remark_input = self.ui.remark_input.clone();
        let mut pref_action: Option<PrefAction> = None;
        let account_id = self.state.active_account().id.clone();
        let is_real_account = self.state.active_account().real.is_some();
        if chat.kind == ChatKind::Group
            && is_real_account
            && !self.ui.member_lists.contains_key(&chat.topic_id)
            && self.ui.members_loading.insert(chat.topic_id.clone())
        {
            if let Some(service) = &self.service {
                service.group_action(
                    &account_id,
                    &chat.topic_id,
                    crate::backend::GroupAction::LoadMembers,
                );
            }
        }
        let group_members = self.ui.member_lists.get(&chat.topic_id).cloned();
        let members_loading = self.ui.members_loading.contains(&chat.topic_id);
        let mut new_member = self.ui.new_member.clone();
        let mut group_action: Option<GroupUiAction> = None;

        ui.column()
            .w(width)
            .h_fill()
            .bg(p.surface)
            .gap(0.0)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .h(64.0)
                    .px(16.0)
                    .pl(18.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        if is_work {
                            ui.row().gap(16.0).items_center().children(|ui| {
                                for (tab_value, key) in [
                                    (PanelTab::Context, "context"),
                                    (PanelTab::Artifacts, "artifacts"),
                                    (PanelTab::Activity, "activity"),
                                ] {
                                    let active = tab == tab_value;
                                    let (_, resp) = ui
                                        .container(
                                            Style::column()
                                                .gap(5.0)
                                                .pt(20.0)
                                                .pb(16.0)
                                                .items_center()

                                        )
                                        .children_with_response(|ui| {
                                            ui.text(t(lang, key))
                                                .text_size(12.5)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if active { p.ink } else { p.muted });
                                            ui.container(
                                                Style::row()
                                                    .w(18.0)
                                                    .h(2.0)
                                                    .rounded(2.0)
                                                    .bg(if active { p.accent } else { Color::hex(0x000000).alpha(0.0) }),
                                            );
                                        });
                                    if resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if resp.clicked() {
                                        tab = tab_value;
                                    }
                                }
                            });
                        } else {
                            ui.text(t(lang, "session_info"))
                                .text_size(13.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink);
                        }
                        if icon_tip_button(ui, IconName::Close, t(lang, "close_panel"), p) {
                            close = true;
                        }
                    });
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));

                ui.scroll().w_fill().h_fill().children(|ui| {
                    ui.column().w_fill().px(18.0).pt(10.0).pb(20.0).gap(14.0).children(|ui| {
                        if is_work {
                            match tab {
                                PanelTab::Context => {
                                    agent_card(ui, approval_state, p, lang);
                                    panel_section_label(ui, t(lang, "agent_context"), Some(t(lang, "edit")), p, &mut edit_context);
                                    context_item(
                                        ui,
                                        IconName::MessageSquare,
                                        pick(lang, "林夏：定价页的对比表我补完了…", "Lin Xia: I finished the pricing comparison…"),
                                        pick(lang, "消息 · 10:31 · 本会话", "Message · 10:31 · this chat"),
                                        p,
                                    );
                                    context_item(
                                        ui,
                                        IconName::MessageSquare,
                                        pick(lang, "你：好，我让小岚一起整理…", "You: On it — I'll have Xiaolan pull it together…"),
                                        pick(lang, "消息 · 10:33 · 本会话", "Message · 10:33 · this chat"),
                                        p,
                                    );
                                    context_item(
                                        ui,
                                        IconName::FileText,
                                        pick(lang, "竞品清单.xlsx", "competitor-list.xlsx"),
                                        pick(lang, "文件 · 18 KB · 10:20", "File · 18 KB · 10:20"),
                                        p,
                                    );
                                    privacy_note(ui, t(lang, "context_only_note"), p);
                                    panel_section_label(ui, t(lang, "shared_files"), Some(t(lang, "artifacts_all")), p, &mut edit_context);
                                    artifacts_list(ui, p, lang, false, &mut artifact_clicked);
                                }
                                PanelTab::Artifacts => {
                                    panel_section_label(ui, t(lang, "artifacts"), None, p, &mut edit_context);
                                    artifacts_list(ui, p, lang, true, &mut artifact_clicked);
                                    privacy_note(ui, pick(lang, "产物保存在当前账户的缓存中；对外分享前会再次确认。", "Artifacts stay in this account's cache; sharing asks again."), p);
                                }
                                PanelTab::Activity => {
                                    panel_section_label(ui, t(lang, "activity"), None, p, &mut edit_context);
                                    activity_list(ui, approval_state, p, lang);
                                    privacy_note(ui, t(lang, "activity_note"), p);
                                }
                            }
                        } else {
                            let is_demo_account = self.state.active_account().demo;
                            generic_profile(
                                ui,
                                &chat,
                                p,
                                lang,
                                compact,
                                is_demo_account,
                                &mut remark_input,
                                &mut pref_action,
                                group_members.as_deref(),
                                members_loading,
                                &mut new_member,
                                &mut group_action,
                                &mut artifact_clicked,
                            );
                        }
                    });
                });
            });

        if tab != self.state.panel_tab {
            self.state.panel_tab = tab;
        }
        if close {
            self.state.panel_open = false;
        }
        if edit_context {
            ui.toast(pick(
                lang,
                "编辑上下文：默认只包含当前账户、当前会话的消息和文件。",
                "Edit context: by default only this account and this conversation are included.",
            ));
        }
        if let Some(name) = artifact_clicked {
            ui.toast(format!("{} · {}", t(lang, "artifacts"), name))
                .icon(IconName::FileText);
        }
        if self.ui.remark_input != remark_input {
            self.ui.remark_input = remark_input;
        }
        if let Some(action) = pref_action {
            self.apply_chat_pref(ui, lang, action);
        }
        self.ui.new_member = new_member;
        if let Some(action) = group_action {
            self.apply_group_action(ui, &account_id, &chat.topic_id, action);
        }
    }

    fn apply_group_action(
        &mut self,
        ui: &mut Ui<'_>,
        account_id: &str,
        topic_id: &str,
        action: GroupUiAction,
    ) {
        use crate::backend::GroupAction as B;
        let Some(service) = &self.service else {
            return;
        };
        let backend_action = match action {
            GroupUiAction::Add(user_id) => {
                let user_id = user_id.trim().to_string();
                if user_id.is_empty() {
                    return;
                }
                self.ui.new_member.clear();
                B::AddMember(user_id)
            }
            GroupUiAction::Remove(user_id) => B::RemoveMember(user_id),
            GroupUiAction::SetAdmin { user_id, admin } => {
                if admin {
                    B::AddAdmin(user_id)
                } else {
                    B::RemoveAdmin(user_id)
                }
            }
            GroupUiAction::Transfer(user_id) => B::TransferOwner(user_id),
            GroupUiAction::Leave => B::Leave,
            GroupUiAction::Dismiss => B::Dismiss,
        };
        service.group_action(account_id, topic_id, backend_action);
        let _ = ui;
    }

    fn apply_chat_pref(&mut self, ui: &mut Ui<'_>, lang: Lang, action: PrefAction) {
        let account_id = self.state.active_account().id.clone();
        let is_real = self.state.active_account().real.is_some();
        match action {
            PrefAction::TogglePin(chat_id) => {
                let topic = self
                    .state
                    .active_account()
                    .chat(&chat_id)
                    .map(|c| c.topic_id.clone());
                let value = self.state.toggle_chat_pin(&chat_id);
                if is_real {
                    if let (Some(topic), Some(value), Some(service)) =
                        (topic, value, self.service.as_ref())
                    {
                        service.set_sticky(&account_id, &topic, value);
                    }
                }
            }
            PrefAction::ToggleMute(chat_id) => {
                let topic = self
                    .state
                    .active_account()
                    .chat(&chat_id)
                    .map(|c| c.topic_id.clone());
                let value = self.state.toggle_chat_mute(&chat_id);
                if is_real {
                    if let (Some(topic), Some(value), Some(service)) =
                        (topic, value, self.service.as_ref())
                    {
                        service.set_mute(&account_id, &topic, value);
                    }
                }
            }
            PrefAction::SaveRemark(chat_id) => {
                let topic = self
                    .state
                    .active_account()
                    .chat(&chat_id)
                    .map(|c| c.topic_id.clone());
                let text = self.ui.remark_input.trim().to_string();
                let remark = if text.is_empty() {
                    None
                } else {
                    Some(text.clone())
                };
                self.state.set_chat_remark(&chat_id, remark.clone());
                if is_real {
                    if let (Some(topic), Some(service)) = (topic, self.service.as_ref()) {
                        service.set_remark(&account_id, &topic, remark);
                    }
                }
                ui.toast(t(lang, "remark_saved"));
            }
        }
    }
}

fn pick<'a>(lang: Lang, zh: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

fn panel_section_label(
    ui: &mut Ui<'_>,
    label: &str,
    action: Option<&str>,
    p: &Palette,
    action_clicked: &mut bool,
) {
    ui.row()
        .w_fill()
        .items_center()
        .justify_between()
        .gap(8.0)
        .children(|ui| {
            ui.text(label.to_uppercase())
                .text_size(10.0)
                .font_weight(FontWeight::BOLD)
                .letter_spacing(0.75)
                .text_color(p.muted);
            if let Some(action) = action {
                let (_, resp) = ui
                    .container(Style::row().px(4.0).py(2.0).rounded(6.0))
                    .children_with_response(|ui| {
                        ui.text(action)
                            .text_size(11.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_strong);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *action_clicked = true;
                }
            }
        });
}

fn agent_card(ui: &mut Ui<'_>, approval: Option<ApprovalState>, p: &Palette, lang: Lang) {
    let (role_key, waiting) = match approval {
        Some(ApprovalState::Pending) => ("agent_waiting", true),
        Some(ApprovalState::Approved) => ("agent_approved", false),
        _ => ("agent_idle", false),
    };
    ui.container(
        Style::row()
            .w_fill()
            .p(11.0)
            .gap(10.0)
            .items_center()
            .bg(p.agent_wash)
            .border(1.0, p.agent_line)
            .rounded(14.0),
    )
    .children(|ui| {
        draw_avatar(ui, &Avatar::Agent, 38.0, p.agent_wash, p);
        ui.column().w_fill().gap(2.0).children(|ui| {
            ui.row().items_center().gap(6.0).children(|ui| {
                ui.text(pick(lang, "小岚", "Xiaolan"))
                    .text_size(13.0)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink);
                agent_badge(ui, lang, p);
            });
            ui.text(format!(
                "{} · {}",
                t(lang, "agent_research"),
                t(lang, role_key)
            ))
            .text_size(11.0)
            .font_weight(if waiting {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if waiting { p.amber_ink } else { p.muted });
        });
    });
}

fn context_item(ui: &mut Ui<'_>, icon: IconName, title: &str, meta: &str, p: &Palette) {
    ui.container(
        Style::row()
            .w_fill()
            .px(9.0)
            .py(8.0)
            .gap(9.0)
            .items_center()
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(11.0),
    )
    .children(|ui| {
        ui.container(
            Style::row()
                .size(28.0, 28.0)
                .items_center()
                .justify_center()
                .bg(p.surface2)
                .rounded(8.0),
        )
        .children(|ui| {
            ui.icon(icon).size(14.0).text_color(p.ink2);
        });
        ui.column().w_fill().gap(1.0).children(|ui| {
            ui.text(title)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink)
                .truncate();
            ui.text(meta).text_size(10.0).text_color(p.muted).truncate();
        });
    });
}

fn privacy_note(ui: &mut Ui<'_>, text: &str, p: &Palette) {
    ui.row().w_fill().gap(7.0).items_start().children(|ui| {
        ui.container(Style::row().pt(2.0)).children(|ui| {
            ui.icon(IconName::Shield)
                .size(13.0)
                .text_color(p.accent_strong);
        });
        ui.text(text).text_size(10.5).text_color(p.muted);
    });
}

fn artifacts_list(
    ui: &mut Ui<'_>,
    p: &Palette,
    lang: Lang,
    all: bool,
    clicked: &mut Option<String>,
) {
    let mut items: Vec<(IconName, Color, Color, String, String)> = vec![
        (
            IconName::Table,
            p.accent_soft,
            p.accent_strong,
            pick(lang, "竞品定价对比表.xlsx", "pricing-comparison.xlsx").to_string(),
            format!("{} · v2 · 24 KB", t(lang, "agent_generated")),
        ),
        (
            IconName::Image,
            p.amber_soft,
            p.amber_ink,
            pick(lang, "发布页首屏 v3", "Landing hero v3").to_string(),
            format!("{} · 10:40 · 860 KB", pick(lang, "苏禾", "Su He")),
        ),
    ];
    if all {
        items.insert(
            1,
            (
                IconName::FileText,
                p.agent_soft,
                p.agent_ink,
                pick(lang, "竞品要点 · 评审版.md", "competitor-notes-review.md").to_string(),
                format!("{} · 10:16 · 6 KB", t(lang, "agent_generated")),
            ),
        );
    }
    for (icon, bg, fg, name, meta) in items {
        let name_for_click = name.clone();
        let (_, resp) = ui
            .container(
                Style::row()
                    .w_fill()
                    .px(9.0)
                    .py(8.0)
                    .gap(9.0)
                    .items_center()
                    .bg(p.paper)
                    .border(1.0, p.line)
                    .rounded(11.0),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(32.0, 32.0)
                        .items_center()
                        .justify_center()
                        .bg(bg)
                        .rounded(9.0),
                )
                .children(|ui| {
                    ui.icon(icon).size(16.0).text_color(fg);
                });
                ui.column().w_fill().gap(1.0).children(|ui| {
                    ui.text(&name)
                        .text_size(12.0)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .truncate();
                    ui.text(&meta)
                        .text_size(10.5)
                        .text_color(p.muted)
                        .truncate();
                });
                ui.icon(IconName::ArrowUpRight)
                    .size(13.0)
                    .text_color(p.muted);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if resp.clicked() {
            *clicked = Some(name_for_click);
        }
    }
}

fn activity_list(ui: &mut Ui<'_>, approval: Option<ApprovalState>, p: &Palette, lang: Lang) {
    activity_row(
        ui,
        p.accent,
        "10:36",
        t(lang, "activity_generated"),
        t(lang, "activity_generated_desc"),
        p,
    );
    activity_row(
        ui,
        p.accent,
        "10:38",
        t(lang, "activity_requested"),
        t(lang, "activity_requested_desc"),
        p,
    );
    match approval {
        Some(ApprovalState::Approved) => activity_row(
            ui,
            p.accent,
            pick(lang, "刚刚", "now"),
            t(lang, "activity_approved"),
            t(lang, "activity_approved_desc"),
            p,
        ),
        Some(ApprovalState::Denied) => activity_row(
            ui,
            p.muted,
            pick(lang, "刚刚", "now"),
            t(lang, "activity_denied"),
            t(lang, "activity_denied_desc"),
            p,
        ),
        _ => activity_row(
            ui,
            p.amber,
            "10:38",
            t(lang, "activity_wait"),
            t(lang, "activity_wait_desc"),
            p,
        ),
    }
}

fn activity_row(ui: &mut Ui<'_>, dot: Color, time: &str, title: &str, desc: &str, p: &Palette) {
    ui.row().w_fill().gap(9.0).items_start().children(|ui| {
        ui.container(Style::row().pt(5.0)).children(|ui| {
            ui.container(Style::row().size(9.0, 9.0).rounded(4.5).bg(dot));
        });
        ui.column().w_fill().gap(2.0).children(|ui| {
            ui.text(time).text_size(10.0).text_color(p.muted);
            ui.text(title)
                .text_size(12.0)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink);
            ui.text(desc).text_size(11.0).text_color(p.muted);
        });
    });
}

fn generic_profile(
    ui: &mut Ui<'_>,
    chat: &Chat,
    p: &Palette,
    lang: Lang,
    compact: bool,
    is_demo: bool,
    remark_input: &mut String,
    pref_action: &mut Option<PrefAction>,
    group_members: Option<&[GroupMember]>,
    members_loading: bool,
    new_member: &mut String,
    group_action: &mut Option<GroupUiAction>,
    clicked: &mut Option<String>,
) {
    let _ = compact;
    ui.column()
        .w_fill()
        .items_center()
        .gap(4.0)
        .pt(12.0)
        .children(|ui| {
            draw_avatar(ui, &chat.avatar, 58.0, p.surface, p);
            ui.text(chat.display_name(lang))
                .text_size(16.0)
                .font_weight(FontWeight::BOLD)
                .text_color(p.ink);
            ui.text(chat.presence.get(lang))
                .text_size(11.5)
                .text_color(p.muted);
        });
    ui.row().w_fill().gap(8.0).children(|ui| {
        fact_box(
            ui,
            t(lang, "session_type"),
            t(
                lang,
                match chat.kind {
                    ChatKind::Group => "group_chat",
                    ChatKind::Direct => "direct_chat",
                    ChatKind::Agent => "agent_chat",
                },
            ),
            p,
        );
        fact_box(
            ui,
            t(lang, "session_visibility"),
            t(lang, "current_account"),
            p,
        );
    });
    ui.column().w_fill().gap(7.0).children(|ui| {
        panel_section_label(ui, t(lang, "preferences"), None, p, &mut false);
        ui.row().w_fill().gap(6.0).children(|ui| {
            let pin_label = if chat.pinned {
                t(lang, "unpin_chat")
            } else {
                t(lang, "pin_chat")
            };
            if choice_chip(ui, pin_label, chat.pinned, p) {
                *pref_action = Some(PrefAction::TogglePin(chat.id.clone()));
            }
            let mute_label = if chat.muted {
                t(lang, "unmute_chat")
            } else {
                t(lang, "mute_chat")
            };
            if choice_chip(ui, mute_label, chat.muted, p) {
                *pref_action = Some(PrefAction::ToggleMute(chat.id.clone()));
            }
        });
        ui.row().w_fill().gap(6.0).items_center().children(|ui| {
            let submitted = ui
                .text_input(remark_input)
                .placeholder(t(lang, "remark"))
                .small()
                .w_fill()
                .submitted();
            if ui
                .button(t(lang, "save_remark"))
                .outline()
                .small()
                .clicked()
                || submitted
            {
                *pref_action = Some(PrefAction::SaveRemark(chat.id.clone()));
            }
        });
    });
    if !is_demo && chat.kind == ChatKind::Group {
        ui.column().w_fill().gap(7.0).children(|ui| {
            panel_section_label(ui, t(lang, "group_members"), None, p, &mut false);
            if members_loading && group_members.is_none() {
                ui.text("…").text_size(12.0).text_color(p.muted);
            }
            let members = group_members.unwrap_or(&[]);
            let me = members.iter().find(|m| m.is_me);
            let i_am_owner = me.is_some_and(|m| m.is_owner);
            let i_am_admin = me.is_some_and(|m| m.is_admin || m.is_owner);
            for member in members {
                ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                    let avatar = Avatar::Initials {
                        initials: L::same(first_letter(member.name.get(lang))),
                        hue: Hue::from_seed(&member.user_id),
                    };
                    draw_avatar(ui, &avatar, 26.0, p.surface, p);
                    ui.column().w_fill().gap(0.0).children(|ui| {
                        ui.row().items_center().gap(5.0).children(|ui| {
                            ui.text(member.name.get(lang))
                                .text_size(11.5)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .truncate();
                            if member.is_owner {
                                ui.text(pick(lang, "群主", "Owner"))
                                    .text_size(9.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.accent_strong);
                            } else if member.is_admin {
                                ui.text(pick(lang, "管理员", "Admin"))
                                    .text_size(9.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.agent_ink);
                            }
                            if member.is_me {
                                ui.text(t(lang, "you")).text_size(9.0).text_color(p.muted);
                            }
                        });
                        let mut actions_row = Vec::new();
                        if i_am_admin && !member.is_owner && !member.is_me {
                            actions_row
                                .push(("remove", GroupUiAction::Remove(member.user_id.clone())));
                        }
                        if i_am_owner && !member.is_owner && !member.is_me {
                            actions_row.push((
                                if member.is_admin {
                                    "revoke_admin"
                                } else {
                                    "make_admin"
                                },
                                GroupUiAction::SetAdmin {
                                    user_id: member.user_id.clone(),
                                    admin: !member.is_admin,
                                },
                            ));
                            actions_row.push((
                                "transfer_owner",
                                GroupUiAction::Transfer(member.user_id.clone()),
                            ));
                        }
                        if !actions_row.is_empty() {
                            ui.row().gap(2.0).children(|ui| {
                                for (label, action) in actions_row {
                                    if ui.button(t(lang, label)).link().small().clicked() {
                                        *group_action = Some(action);
                                    }
                                }
                            });
                        }
                    });
                });
            }
            if i_am_admin {
                ui.row()
                    .w_fill()
                    .gap(6.0)
                    .items_center()
                    .pt(2.0)
                    .children(|ui| {
                        let submitted = ui
                            .text_input(new_member)
                            .placeholder(t(lang, "new_member_placeholder"))
                            .small()
                            .w_fill()
                            .submitted();
                        if ui.button(t(lang, "add_member")).outline().small().clicked() || submitted
                        {
                            if !new_member.trim().is_empty() {
                                *group_action =
                                    Some(GroupUiAction::Add(new_member.trim().to_string()));
                            }
                        }
                    });
            }
            ui.row().w_fill().gap(6.0).pt(2.0).children(|ui| {
                if i_am_owner {
                    if ui
                        .button(t(lang, "dismiss_group"))
                        .outline()
                        .small()
                        .clicked()
                    {
                        *group_action = Some(GroupUiAction::Dismiss);
                    }
                } else if ui
                    .button(t(lang, "leave_group"))
                    .outline()
                    .small()
                    .clicked()
                {
                    *group_action = Some(GroupUiAction::Leave);
                }
            });
        });
    }
    ui.column().w_fill().gap(8.0).children(|ui| {
        panel_section_label(ui, t(lang, "shared_files"), None, p, &mut false);
        if !is_demo {
            ui.text(t(lang, "no_shared_files"))
                .text_size(11.5)
                .text_color(p.muted);
            return;
        }
        let (_, resp) = ui
            .container(
                Style::row()
                    .w_fill()
                    .px(9.0)
                    .py(8.0)
                    .gap(9.0)
                    .items_center()
                    .bg(p.paper)
                    .border(1.0, p.line)
                    .rounded(11.0),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(32.0, 32.0)
                        .items_center()
                        .justify_center()
                        .bg(p.accent_soft)
                        .rounded(9.0),
                )
                .children(|ui| {
                    ui.icon(IconName::Table)
                        .size(16.0)
                        .text_color(p.accent_strong);
                });
                ui.column().w_fill().gap(1.0).children(|ui| {
                    ui.text("项目排期.gsheet")
                        .text_size(12.0)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink);
                    ui.text(format!(
                        "{} · {}",
                        chat.name.get(lang),
                        pick(lang, "昨天", "yesterday")
                    ))
                    .text_size(10.5)
                    .text_color(p.muted);
                });
                ui.icon(IconName::ArrowUpRight)
                    .size(13.0)
                    .text_color(p.muted);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if resp.clicked() {
            *clicked = Some("项目排期.gsheet".into());
        }
    });
    privacy_note(ui, t(lang, "profile_note"), p);
}

fn fact_box(ui: &mut Ui<'_>, label: &str, value: &str, p: &Palette) {
    ui.container(
        Style::column()
            .w_fill()
            .p(10.0)
            .gap(3.0)
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(11.0),
    )
    .children(|ui| {
        ui.text(label.to_uppercase())
            .text_size(9.0)
            .font_weight(FontWeight::BOLD)
            .letter_spacing(0.6)
            .text_color(p.muted);
        ui.text(value)
            .text_size(12.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.ink);
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Settings and add-account modals
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn remove_account_ui(&mut self, index: usize) {
        if self.state.remove_account(index) {
            self.stop_voice();
        }
    }

    fn settings_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let theme = self.state.theme;
        let accounts = self.state.accounts.clone();
        let mut confirm_remove = self.ui.confirm_remove;
        let mut set_theme: Option<ThemeMode> = None;
        let mut set_lang: Option<Lang> = None;
        let mut search_shortcut = self.search_shortcut.clone();
        let mut select_shortcut = self.select_shortcut.clone();
        let orig_search_shortcut = search_shortcut.clone();
        let orig_select_shortcut = select_shortcut.clone();
        let mut remove_index: Option<usize> = None;
        let mut close = false;
        let scrim = if p.is_dark {
            Color::hex(0x000000).alpha(0.5)
        } else {
            Color::hex(0x081512).alpha(0.24)
        };

        ui.overlay(Place::Fill)
            .fill()
            .bg(scrim)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w(520.0)
                        .max_w(560.0)
                        .p(22.0)
                        .gap(14.0)
                        .bg(p.surface)
                        .border(1.0, p.line)
                        .rounded(18.0),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            ui.text(t(lang, "settings"))
                                .text_size(18.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });

                    section_heading(ui, t(lang, "appearance"), p);
                    ui.row().gap(8.0).children(|ui| {
                        if choice_chip(ui, t(lang, "light"), theme == ThemeMode::Light, p) {
                            set_theme = Some(ThemeMode::Light);
                        }
                        if choice_chip(ui, t(lang, "dark"), theme == ThemeMode::Dark, p) {
                            set_theme = Some(ThemeMode::Dark);
                        }
                    });

                    section_heading(ui, t(lang, "language"), p);
                    ui.row().gap(8.0).children(|ui| {
                        if choice_chip(ui, t(lang, "chinese"), lang == Lang::Zh, p) {
                            set_lang = Some(Lang::Zh);
                        }
                        if choice_chip(ui, t(lang, "english"), lang == Lang::En, p) {
                            set_lang = Some(Lang::En);
                        }
                    });

                    section_heading(ui, t(lang, "shortcuts"), p);
                    ui.column().w_fill().gap(6.0).children(|ui| {
                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                            ui.text(t(lang, "shortcut_search"))
                                .text_size(11.5)
                                .text_color(p.ink2)
                                .w(120.0);
                            if choice_chip(ui, "Ctrl/⌘ K", search_shortcut == "mod+k", p) {
                                search_shortcut = "mod+k".into();
                            }
                            if choice_chip(ui, "Ctrl/⌘ F", search_shortcut == "mod+f", p) {
                                search_shortcut = "mod+f".into();
                            }
                        });
                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                            ui.text(t(lang, "shortcut_select"))
                                .text_size(11.5)
                                .text_color(p.ink2)
                                .w(120.0);
                            if choice_chip(ui, "Ctrl/⌘ ⇧ M", select_shortcut == "mod-shift-m", p)
                            {
                                select_shortcut = "mod-shift-m".into();
                            }
                            if choice_chip(ui, "Ctrl/⌘ ⇧ S", select_shortcut == "mod-shift-s", p)
                            {
                                select_shortcut = "mod-shift-s".into();
                            }
                        });
                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                            ui.text(t(lang, "shortcut_paste"))
                                .text_size(11.5)
                                .text_color(p.ink2)
                                .w(180.0);
                            ui.text("Ctrl/⌘ ⇧ V").text_size(11.0).text_color(p.muted);
                        });
                    });

                    section_heading(ui, t(lang, "accounts"), p);
                    ui.column().w_fill().gap(6.0).children(|ui| {
                        for (idx, account) in accounts.iter().enumerate() {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .px(10.0)
                                    .py(8.0)
                                    .gap(10.0)
                                    .items_center()
                                    .bg(p.paper)
                                    .border(1.0, p.line)
                                    .rounded(11.0),
                            )
                            .children(|ui| {
                                let avatar = Avatar::Initials {
                                    initials: account.initials.clone(),
                                    hue: account.hue,
                                };
                                draw_avatar(ui, &avatar, 30.0, p.paper, p);
                                ui.column().w_fill().gap(1.0).children(|ui| {
                                    ui.text(account.name.get(lang))
                                        .text_size(12.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.ink)
                                        .truncate();
                                    let sub = if account.demo {
                                        t(lang, "demo_account").to_string()
                                    } else {
                                        format!(
                                            "{} · {}",
                                            t(lang, "connected_account"),
                                            account
                                                .real
                                                .as_ref()
                                                .map(|r| r.endpoint.as_str())
                                                .unwrap_or("")
                                        )
                                    };
                                    ui.text(sub).text_size(10.5).text_color(p.muted).truncate();
                                });
                                if account.demo {
                                    ui.text(t(lang, "demo_account"))
                                        .text_size(10.0)
                                        .text_color(p.faint);
                                } else {
                                    let confirming = confirm_remove == Some(idx);
                                    let label = if confirming {
                                        t(lang, "remove_account_confirm")
                                    } else {
                                        t(lang, "remove_account")
                                    };
                                    if ui.button(label).ghost().small().clicked() {
                                        if confirming {
                                            remove_index = Some(idx);
                                            confirm_remove = None;
                                        } else {
                                            confirm_remove = Some(idx);
                                        }
                                    }
                                }
                            });
                        }
                    });

                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                    ui.text(t(lang, "about"))
                        .text_size(11.5)
                        .text_color(p.muted);
                    ui.text(t(lang, "saved_accounts_hint"))
                        .text_size(10.5)
                        .text_color(p.faint);

                    ui.row().w_fill().justify_end().children(|ui| {
                        if ui.button(t(lang, "close")).outline().small().clicked() {
                            close = true;
                        }
                    });
                });
            });

        self.ui.confirm_remove = confirm_remove;
        if let Some(theme) = set_theme {
            self.state.theme = theme;
            self.persist();
        }
        if let Some(lang) = set_lang {
            self.state.lang = lang;
            self.persist();
        }
        if search_shortcut != orig_search_shortcut || select_shortcut != orig_select_shortcut {
            self.search_shortcut = search_shortcut;
            self.select_shortcut = select_shortcut;
            self.persist();
        }
        if let Some(index) = remove_index {
            self.remove_account_ui(index);
            self.persist();
        }
        if close {
            self.ui.settings_open = false;
            self.ui.confirm_remove = None;
        }
    }

    /// First-run and post-logout screen. No fixture accounts are created in the
    /// normal build; the user signs in to a real RestSend server here.
    fn welcome_screen(&mut self, ui: &mut Ui<'_>, p: &Palette, w: f32, h: f32) {
        let lang = self.state.lang;
        let theme = self.state.theme;
        let mut form = LoginForm {
            endpoint: self.ui.login_form.endpoint.clone(),
            email: self.ui.login_form.email.clone(),
            password: self.ui.login_form.password.clone(),
            token: self.ui.login_form.token.clone(),
        };
        let busy = self.ui.login_busy;
        let error = self.ui.login_error.clone();
        let mut submit = false;
        let mut set_theme: Option<ThemeMode> = None;
        let mut set_lang: Option<Lang> = None;
        let left_w = (w * 0.42).clamp(360.0, 560.0);

        ui.row().w(w).h(h).gap(0.0).children(|ui| {
            // Brand side
            ui.column()
                .w(left_w)
                .h_fill()
                .bg_gradient(p.rail_gradient())
                .p(40.0)
                .justify_between()
                .children(|ui| {
                    ui.column().gap(18.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .size(48.0, 48.0)
                                .items_center()
                                .justify_center()
                                .rounded(15.0)
                                .bg(p.rail_ink.alpha(0.10))
                                .border(1.0, p.rail_ink.alpha(0.14)),
                        )
                        .children(|ui| {
                            ui.icon(IconName::Sparkle).size(24.0).text_color(p.rail_ink);
                        });
                        ui.text("RestSend Desktop")
                            .text_size(30.0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.rail_ink);
                        ui.text(t(lang, "welcome_tagline"))
                            .text_size(14.0)
                            .text_color(p.rail_ink.alpha(0.80));
                        ui.container(
                            Style::row()
                                .w(36.0)
                                .h(2.0)
                                .rounded(1.0)
                                .bg(p.rail_ink.alpha(0.22))
                                .my(8.0),
                        );
                        for key in [
                            "welcome_point_accounts",
                            "welcome_point_work",
                            "welcome_point_real",
                        ] {
                            ui.row().gap(9.0).items_center().children(|ui| {
                                ui.icon(IconName::Check)
                                    .size(15.0)
                                    .text_color(p.rail_ink.alpha(0.85));
                                ui.text(t(lang, key))
                                    .text_size(12.5)
                                    .text_color(p.rail_ink.alpha(0.76));
                            });
                        }
                    });
                    ui.text(t(lang, "about"))
                        .text_size(10.5)
                        .text_color(p.rail_ink.alpha(0.52));
                });

            // Sign-in side
            ui.column()
                .w(Sizing::FILL)
                .h_fill()
                .bg(p.chat_bg)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_end()
                        .px(26.0)
                        .pt(20.0)
                        .gap(8.0)
                        .children(|ui| {
                            let lang_label = if lang == Lang::Zh {
                                "English"
                            } else {
                                "简体中文"
                            };
                            if choice_chip(ui, lang_label, false, p) {
                                set_lang = Some(lang.toggle());
                            }
                            let theme_label = match theme {
                                ThemeMode::Light => t(lang, "dark"),
                                ThemeMode::Dark => t(lang, "light"),
                            };
                            if choice_chip(ui, theme_label, false, p) {
                                set_theme = Some(theme.toggled());
                            }
                        });
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h_fill()
                            .items_center()
                            .justify_center()
                            .px(30.0)
                            .pb(36.0),
                    )
                    .children(|ui| {
                        ui.container(
                            Style::column()
                                .w(430.0)
                                .max_w(480.0)
                                .p(26.0)
                                .gap(11.0)
                                .bg(p.surface)
                                .border(1.0, p.line)
                                .rounded(20.0),
                        )
                        .children(|ui| {
                            ui.row().w_fill().items_center().gap(9.0).children(|ui| {
                                ui.icon(IconName::Shield)
                                    .size(19.0)
                                    .text_color(p.accent_strong);
                                ui.text(t(lang, "welcome_title"))
                                    .text_size(19.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                            });
                            ui.text(t(lang, "welcome_note"))
                                .text_size(11.5)
                                .text_color(p.muted);
                            form_field(ui, t(lang, "server_url"), &mut form.endpoint, false, p);
                            form_field(ui, t(lang, "email"), &mut form.email, false, p);
                            form_field(ui, t(lang, "password"), &mut form.password, true, p);
                            form_field(ui, t(lang, "token_optional"), &mut form.token, true, p);
                            if let Some(error) = &error {
                                ui.text(error).text_size(11.5).text_color(p.danger);
                            }
                            ui.row()
                                .w_fill()
                                .items_center()
                                .justify_end()
                                .pt(8.0)
                                .children(|ui| {
                                    let can_submit = !form.endpoint.trim().is_empty()
                                        && !form.email.trim().is_empty()
                                        && (!form.password.is_empty()
                                            || !form.token.trim().is_empty());
                                    if ui
                                        .button(if busy {
                                            t(lang, "signing_in")
                                        } else {
                                            t(lang, "welcome_sign_in")
                                        })
                                        .primary()
                                        .loading(busy)
                                        .disabled(busy || !can_submit)
                                        .clicked()
                                    {
                                        submit = true;
                                    }
                                });
                        });
                    });
                });
        });

        self.ui.login_form = form;
        if let Some(theme) = set_theme {
            self.state.theme = theme;
            self.persist();
        }
        if let Some(lang) = set_lang {
            self.state.lang = lang;
            self.persist();
        }
        if submit && !busy {
            self.ui.login_busy = true;
            self.ui.login_error = None;
            self.begin_login(ui);
        }
    }

    fn login_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut form = LoginForm {
            endpoint: self.ui.login_form.endpoint.clone(),
            email: self.ui.login_form.email.clone(),
            password: self.ui.login_form.password.clone(),
            token: self.ui.login_form.token.clone(),
        };
        let busy = self.ui.login_busy;
        let mut close = false;
        let mut submit = false;
        let scrim = if p.is_dark {
            Color::hex(0x000000).alpha(0.5)
        } else {
            Color::hex(0x081512).alpha(0.24)
        };

        ui.overlay(Place::Fill)
            .fill()
            .bg(scrim)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w(440.0)
                        .p(22.0)
                        .gap(10.0)
                        .bg(p.surface)
                        .border(1.0, p.line)
                        .rounded(18.0),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            ui.text(t(lang, "add_account_title"))
                                .text_size(18.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    ui.text(t(lang, "add_account_subtitle"))
                        .text_size(11.5)
                        .text_color(p.muted);
                    form_field(ui, t(lang, "server_url"), &mut form.endpoint, false, p);
                    form_field(ui, t(lang, "email"), &mut form.email, false, p);
                    form_field(ui, t(lang, "password"), &mut form.password, true, p);
                    form_field(ui, t(lang, "token_optional"), &mut form.token, true, p);
                    if let Some(error) = &self.ui.login_error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_end()
                        .gap(8.0)
                        .pt(6.0)
                        .children(|ui| {
                            if ui
                                .button(t(lang, "cancel"))
                                .ghost()
                                .small()
                                .disabled(busy)
                                .clicked()
                            {
                                close = true;
                            }
                            let can_submit = !form.endpoint.trim().is_empty()
                                && !form.email.trim().is_empty()
                                && (!form.password.is_empty() || !form.token.trim().is_empty());
                            if ui
                                .button(if busy {
                                    t(lang, "signing_in")
                                } else {
                                    t(lang, "sign_in")
                                })
                                .primary()
                                .small()
                                .loading(busy)
                                .disabled(busy || !can_submit)
                                .clicked()
                            {
                                submit = true;
                            }
                        });
                });
            });

        self.ui.login_form = form;
        if close && !busy {
            self.ui.login_open = false;
            self.ui.login_error = None;
        }
        if submit && !busy {
            self.ui.login_busy = true;
            self.ui.login_error = None;
            self.begin_login(ui);
        }
    }

    /// Small create-group dialog for real accounts: name + comma-separated member ids.
    fn group_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut name = self.ui.group_name.clone();
        let mut members = self.ui.group_members.clone();
        let mut close = false;
        let mut submit = false;
        let error = self.ui.group_error.clone();
        let scrim = if p.is_dark {
            Color::hex(0x000000).alpha(0.5)
        } else {
            Color::hex(0x081512).alpha(0.24)
        };

        ui.overlay(Place::Fill)
            .fill()
            .bg(scrim)
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w(440.0)
                        .p(22.0)
                        .gap(10.0)
                        .bg(p.surface)
                        .border(1.0, p.line)
                        .rounded(18.0),
                )
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            ui.text(t(lang, "new_group"))
                                .text_size(18.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    form_field(ui, t(lang, "group_name"), &mut name, false, p);
                    form_field(ui, t(lang, "group_members"), &mut members, false, p);
                    if let Some(error) = &error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_end()
                        .gap(8.0)
                        .pt(6.0)
                        .children(|ui| {
                            if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                close = true;
                            }
                            if ui
                                .button(t(lang, "create_group"))
                                .primary()
                                .small()
                                .clicked()
                            {
                                submit = true;
                            }
                        });
                });
            });
        self.ui.group_name = name;
        self.ui.group_members = members;
        if close {
            self.ui.group_open = false;
            self.ui.group_error = None;
        }
        if submit {
            let account_id = self.state.active_account().id.clone();
            let is_real = self.state.active_account().real.is_some();
            let member_list: Vec<String> = self
                .ui
                .group_members
                .split(|c: char| c == ',' || c == ';' || c == '\n' || c.is_whitespace())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !is_real {
                self.ui.group_error = Some(t(lang, "group_real_only").to_string());
            } else if self.ui.group_name.trim().is_empty() || member_list.len() < 2 {
                self.ui.group_error = Some(t(lang, "group_required").to_string());
            } else if let Some(service) = &self.service {
                service.create_group(&account_id, self.ui.group_name.trim(), member_list);
                self.ui.group_open = false;
                self.ui.group_error = None;
                self.ui.group_name.clear();
                self.ui.group_members.clear();
            }
        }
    }

    /// Starts an asynchronous sign-in through the RestSend service bridge.
    fn begin_login(&mut self, _ui: &mut Ui<'_>) {
        let form = &self.ui.login_form;
        if form.endpoint.trim().is_empty() || form.email.trim().is_empty() {
            self.ui.login_busy = false;
            self.ui.login_error = Some(t(self.state.lang, "login_required").to_string());
            return;
        }
        if let Some(service) = &self.service {
            service.login(
                form.endpoint.trim().to_string(),
                form.email.trim().to_string(),
                form.password.clone(),
                form.token.clone(),
            );
        } else {
            self.ui.login_busy = false;
            self.ui.login_error = Some(format!(
                "{}: {}",
                t(self.state.lang, "login_failed"),
                t(self.state.lang, "backend_not_ready")
            ));
        }
    }
}

fn section_heading(ui: &mut Ui<'_>, label: &str, p: &Palette) {
    ui.text(label.to_uppercase())
        .text_size(10.0)
        .font_weight(FontWeight::BOLD)
        .letter_spacing(0.75)
        .text_color(p.muted);
}

fn choice_chip(ui: &mut Ui<'_>, label: &str, active: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .h(32.0)
                .px(12.0)
                .items_center()
                .bg(if active { p.ink } else { p.paper })
                .border(1.0, if active { p.ink } else { p.line })
                .rounded(9.0),
        )
        .children_with_response(|ui| {
            ui.row().items_center().gap(6.0).children(|ui| {
                if active {
                    ui.icon(IconName::Check).size(13.0).text_color(p.surface);
                }
                ui.text(label)
                    .text_size(12.0)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { p.surface } else { p.ink2 });
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn form_field(ui: &mut Ui<'_>, label: &str, value: &mut String, password: bool, p: &Palette) {
    ui.column().w_fill().gap(4.0).children(|ui| {
        ui.text(label)
            .text_size(11.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.ink2);
        if password {
            ui.text_input(value)
                .w_fill()
                .placeholder(label)
                .small()
                .password();
        } else {
            ui.text_input(value).w_fill().placeholder(label).small();
        }
    });
    let _ = p;
}

fn landing_text(p: &mut Painter<'_>, font: Font, at: (f32, f32), text: &str, color: Color) {
    p.text(font, (at.0, at.1 - font.size * 0.80), text, color);
}

fn paint_landing_canvas(ui: &mut Ui<'_>) {
    ui.canvas(336.0, 198.0).paint(|p| {
        let (w, h) = p.size();
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = w / 336.0;
        let y = |v: f32| v * s;
        let ink = Color::hex(0x163d33);
        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), 0.0, Color::hex(0xedf2e9));
        p.rounded(
            cpui::Rect::new(w * 0.72, -h * 0.35, h * 1.1, h * 1.1),
            h * 0.55,
            Color::hex(0xcfe3d5),
        );
        p.rounded(
            cpui::Rect::new(-h * 0.28, h * 0.78, h * 0.62, h * 0.62),
            h * 0.31,
            Color::hex(0xe7dbc4).alpha(0.8),
        );

        // Brand and date pill
        p.rounded(
            cpui::Rect::new(y(16.0), y(13.0), y(12.0), y(12.0)),
            y(4.0),
            Color::hex(0x1c5d4d),
        );
        p.line(
            (y(19.0), y(18.0)),
            (y(25.0), y(18.0)),
            y(1.0),
            Color::hex(0xd9efe6),
        );
        p.line(
            (y(19.0), y(21.0)),
            (y(23.0), y(21.0)),
            y(1.0),
            Color::hex(0xd9efe6),
        );
        landing_text(
            p,
            Font::ui(y(9.0)).weight(FontWeight::BOLD),
            (y(33.0), y(22.0)),
            "morrow",
            ink,
        );
        p.rounded(
            cpui::Rect::new(w - y(58.0), y(11.0), y(44.0), y(15.0)),
            y(8.0),
            Color::hex(0xffffff).alpha(0.75),
        );
        paint_centered_text(
            p,
            Font::ui(y(5.0)).weight(FontWeight::BOLD),
            "JUL 18",
            w - y(36.0),
            y(18.5),
            Color::hex(0x4e5f58),
        );

        // Headline
        let hero = Font::ui(y(22.0)).weight(FontWeight::BOLD);
        landing_text(p, hero, (y(15.0), y(63.0)), "Small teams,", ink);
        landing_text(p, hero, (y(15.0), y(86.0)), "clear work.", ink);
        p.rounded(
            cpui::Rect::new(y(16.0), y(97.0), y(100.0), y(3.0)),
            y(1.5),
            Color::hex(0xa5c0b2),
        );
        p.rounded(
            cpui::Rect::new(y(16.0), y(103.0), y(79.0), y(3.0)),
            y(1.5),
            Color::hex(0xbdd2c6),
        );

        // CTAs
        p.rounded(
            cpui::Rect::new(y(16.0), y(117.0), y(58.0), y(19.0)),
            y(9.5),
            Color::hex(0x1c6a57),
        );
        paint_centered_text(
            p,
            Font::ui(y(6.2)).weight(FontWeight::BOLD),
            "Start free",
            y(45.0),
            y(126.5),
            Color::hex(0xf4fbf8),
        );
        p.rounded(
            cpui::Rect::new(y(80.0), y(117.0), y(56.0), y(19.0)),
            y(9.5),
            Color::hex(0xaec7ba),
        );
        p.rounded(
            cpui::Rect::new(y(81.0), y(118.0), y(54.0), y(17.0)),
            y(8.5),
            Color::hex(0xedf2e9),
        );
        paint_centered_text(
            p,
            Font::ui(y(5.6)).weight(FontWeight::SEMIBOLD),
            "See how it works",
            y(108.0),
            y(126.5),
            Color::hex(0x31594e),
        );

        // Board card
        let bx = w - y(122.0);
        let by = y(36.0);
        let bw = y(104.0);
        let bh = y(130.0);
        p.rounded(
            cpui::Rect::new(bx + y(1.0), by + y(5.0), bw, bh),
            y(10.0),
            Color::hex(0x14352c).alpha(0.12),
        );
        p.rounded(
            cpui::Rect::new(bx, by, bw, bh),
            y(10.0),
            Color::hex(0xffffff),
        );
        p.rounded(
            cpui::Rect::new(bx + y(8.0), by + y(8.0), y(13.0), y(13.0)),
            y(6.5),
            Color::hex(0x1c6a57),
        );
        p.icon(
            IconName::Check,
            cpui::Rect::new(bx + y(10.5), by + y(10.5), y(8.0), y(8.0)),
            Color::hex(0xe9f6f1),
        );
        landing_text(
            p,
            Font::ui(y(6.4)).weight(FontWeight::BOLD),
            (bx + y(26.0), by + y(17.0)),
            "Launch",
            Color::hex(0x213c35),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(42.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0xd9916e),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(34.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0x7da1d0),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(26.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0xb681ae),
        );

        // Rows
        let rows = [
            (0xedf7f1u32, "DONE", 0xcfe9dcu32, 0x256652u32, true),
            (0xffffff, "REVIEW", 0xf5e7cc, 0x8c611du32, false),
            (0xffffff, "TODO", 0xf0eee9, 0x7e8983, false),
        ];
        for (i, (bg, pill, pill_bg, pill_fg, done)) in rows.iter().enumerate() {
            let ry = by + y(29.0) + i as f32 * y(31.0);
            let rw = bw - y(16.0);
            p.rounded(
                cpui::Rect::new(bx + y(8.0), ry, rw, y(26.0)),
                y(6.0),
                Color::hex(*bg),
            );
            if !*done {
                p.circle(
                    (bx + y(17.0), ry + y(13.0)),
                    y(4.0),
                    y(1.5),
                    Color::hex(0xb9c9c1),
                );
            } else {
                p.rounded(
                    cpui::Rect::new(bx + y(12.0), ry + y(8.0), y(10.0), y(10.0)),
                    y(5.0),
                    Color::hex(0x1d7a63),
                );
                p.icon(
                    IconName::Check,
                    cpui::Rect::new(bx + y(13.5), ry + y(9.5), y(7.0), y(7.0)),
                    Color::hex(0xf1faf6),
                );
            }
            p.rounded(
                cpui::Rect::new(bx + y(26.0), ry + y(9.0), rw * 0.52, y(3.5)),
                y(1.75),
                Color::hex(if *done { 0x4c6c61 } else { 0x6e8179 }),
            );
            p.rounded(
                cpui::Rect::new(bx + y(26.0), ry + y(15.5), rw * 0.34, y(3.0)),
                y(1.5),
                Color::hex(0xa6c3b6),
            );
            p.rounded(
                cpui::Rect::new(bx + rw - y(12.0), ry + y(7.0), y(26.0), y(12.0)),
                y(6.0),
                Color::hex(*pill_bg),
            );
            paint_centered_text(
                p,
                Font::ui(y(4.2)).weight(FontWeight::BOLD),
                pill,
                bx + rw + y(1.0),
                ry + y(13.0),
                Color::hex(*pill_fg),
            );
        }
        let py = by + bh - y(24.0);
        p.rounded(
            cpui::Rect::new(bx + y(8.0), py, bw - y(16.0), y(3.6)),
            y(1.8),
            Color::hex(0xe8ede9),
        );
        p.rounded(
            cpui::Rect::new(bx + y(8.0), py, (bw - y(16.0)) * 0.57, y(3.6)),
            y(1.8),
            Color::hex(0x1d7a63),
        );
        landing_text(
            p,
            Font::ui(y(4.6)).weight(FontWeight::SEMIBOLD),
            (bx + y(8.0), py + y(12.0)),
            "4 of 7 complete",
            Color::hex(0x7e8e87),
        );

        // Floating note
        let fx = bx - y(46.0);
        let fy = by + bh - y(16.0);
        p.rounded(
            cpui::Rect::new(fx + y(1.0), fy + y(4.0), y(68.0), y(28.0)),
            y(8.0),
            Color::hex(0x14352c).alpha(0.14),
        );
        p.rounded(
            cpui::Rect::new(fx, fy, y(68.0), y(28.0)),
            y(8.0),
            Color::hex(0xffffff),
        );
        p.rounded(
            cpui::Rect::new(fx + y(6.0), fy + y(7.0), y(14.0), y(14.0)),
            y(5.0),
            Color::hex(0xefeafb),
        );
        p.icon(
            IconName::Sparkle,
            cpui::Rect::new(fx + y(8.0), fy + y(9.0), y(10.0), y(10.0)),
            Color::hex(0x6958be),
        );
        landing_text(
            p,
            Font::ui(y(4.8)).weight(FontWeight::BOLD),
            (fx + y(24.0), fy + y(12.0)),
            "Review ready",
            Color::hex(0x2c423b),
        );
        landing_text(
            p,
            Font::ui(y(4.0)),
            (fx + y(24.0), fy + y(19.0)),
            "3 insights for launch",
            Color::hex(0x87958e),
        );
    });
}

// Remaining implementations (context panel, modals) are below in this file.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_letter_is_safe_for_any_name() {
        assert_eq!(first_letter("林夏"), "林");
        assert_eq!(first_letter("  ada"), "A");
        assert_eq!(first_letter(""), "?");
        assert_eq!(first_letter("   "), "?");
    }

    #[test]
    fn previews_localise_text_image_voice_and_recall() {
        let mut text = Message {
            id: "m".into(),
            from: Sender::Them,
            sender: Some(l("林夏", "Lin Xia")),
            hue: Hue::Clay,
            time: "10:31".into(),
            kind: MessageKind::Text {
                text: l("你好", "Hello"),
            },
            reactions: Vec::new(),
            quote: None,
            status: None,
        };
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("你好")
        );
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("Hello")
        );
        text.kind = MessageKind::Image(ImageCard {
            caption: L::default(),
            source: ImageSource::Unavailable,
        });
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("图片")
        );
        text.kind = MessageKind::Voice(VoiceCard {
            duration_secs: 3,
            waveform: vec![],
            source: VoiceSource::Unavailable,
        });
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("Voice message")
        );
        text.kind = MessageKind::Recalled;
        text.from = Sender::Me;
        assert_eq!(
            preview_for_message(&text, Lang::Zh).as_deref(),
            Some("你 撤回了一条消息")
        );
        assert_eq!(
            preview_for_message(&text, Lang::En).as_deref(),
            Some("You recalled a message")
        );
        text.kind = MessageKind::Divider {
            label: L::default(),
        };
        assert_eq!(preview_for_message(&text, Lang::Zh), None);
    }
}
