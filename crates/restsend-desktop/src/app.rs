//! CPUI view and interaction layer.
//!
//! The layout follows `desktop/ui-concept.html`: a dark account rail, a quiet
//! conversation pane, a chat-first timeline and a collapsible work panel.
//! Domain transitions live in `model.rs`; this file only translates them into
//! widgets and paints the custom visuals (avatars, waveform, landing preview).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{
    App, AppControl, Appearance, Bitmap, ClipboardImage, Color, ColorStop, CursorIcon, FileDialog,
    Font, FontWeight, GradientShape, IconName, Key, Locale, Options, Painter, Place, Scrollbar,
    Shortcut, Sizing, Style, ToastPosition, Ui, Window,
};
use cpui_desktop::{SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};

use crate::backend::{self, Backend, BackendEvent, GroupSettingsView, NoticeView, UserView};
use crate::bootstrap;
use crate::build_info;
use crate::i18n::{t, Lang};
use crate::model::*;
use crate::oauth;
use crate::platform::{self, SavedAccount, SettingsFile};
use crate::telemetry;
use crate::theme::{cpui_theme, Palette};
use crate::update::{self, PendingUpdate, UpdateCheckOutcome, UpdateInfo};
use crate::urlhandler::{self, UrlAction};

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

#[derive(Clone, Debug)]
struct TypingPeer {
    user_id: Option<String>,
    until: Instant,
}

#[derive(Clone, Debug)]
enum PendingDirectKind {
    Open,
    Send(String),
    Compose(String),
}

#[derive(Clone, Debug)]
struct PendingDirectAction {
    account_id: String,
    target: String,
    kind: PendingDirectKind,
    created: Instant,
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
    confirm: Option<ConfirmAction>,
    group_open: bool,
    group_name: String,
    group_members: Vec<String>,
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
    remark_editing: bool,
    tag_input: String,
    tag_editing: bool,
    chat_bg_view: (f32, f32),
    chat_search_open: bool,
    chat_search: String,
    download_attempted: HashSet<String>,
    open_after_download: HashSet<String>,
    member_lists: HashMap<String, Vec<GroupMember>>,
    members_loading: HashSet<String>,
    new_member: String,
    knocks: HashMap<String, Vec<crate::backend::GroupKnockView>>,
    knocks_loading: HashSet<String>,
    join_open: bool,
    join_topic_id: String,
    join_message: String,
    join_busy: bool,
    join_lookup: Option<(String, u32)>,
    join_error: Option<String>,
    settings_tag_edit: Option<String>,
    settings_tag_input: String,
    notices: HashMap<String, NoticeView>,
    notice_expanded: HashSet<String>,
    contacts_open: bool,
    contact_query: String,
    contact_busy: bool,
    contact_result: Option<UserView>,
    contact_error: Option<String>,
    settings_tab: SettingsTab,
    profile_mode: bool,
    member_search: String,
    media_scan: Option<(String, String, usize)>,
    image_order: VecDeque<String>,
    topic_settings: HashMap<String, GroupSettingsView>,
    profile_name_input: String,
    profile_name_for: Option<String>,
    profile_updating: bool,
    avatar_preview: HashMap<String, Bitmap>,
    account_switcher_open: bool,
    tag_search: String,
    list_width: f32,
    list_collapsed: bool,
    list_drag: Option<f32>,
    update_auto_started: bool,
    update_checking: bool,
    update_downloading: bool,
    update_available: Option<(UpdateInfo, bool)>,
    update_downloaded: Option<PendingUpdate>,
    update_error: Option<String>,
    update_uptodate: bool,
    typing: HashMap<(String, String), TypingPeer>,
    typing_sent: HashMap<(String, String), Instant>,
    sso_waiting: bool,
    sso_auto_started: bool,
    pending_urls: VecDeque<String>,
    pending_direct: Option<PendingDirectAction>,
    pending_chat_action: Option<(String, PendingDirectKind)>,
    bot_action_pending: HashSet<(String, String)>,
    bot_action_errors: HashMap<String, String>,
}

impl UiState {
    fn insert_image(&mut self, id: String, bitmap: Bitmap) {
        if self.loaded_images.insert(id.clone(), bitmap).is_none() {
            self.image_order.push_back(id);
        }
        const MAX_LOADED_IMAGES: usize = 60;
        while self.loaded_images.len() > MAX_LOADED_IMAGES {
            let Some(old) = self.image_order.pop_front() else {
                break;
            };
            self.loaded_images.remove(&old);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfirmAction {
    ClearMessages {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    DeleteConversation {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    RemoveAccount {
        index: usize,
        account_id: String,
    },
    DeleteTag {
        tag: String,
    },
    RemoveContact {
        account_id: String,
        user_id: String,
    },
    RemoveMember {
        account_id: String,
        topic_id: String,
        user_id: String,
    },
    DismissGroup {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    LeaveGroup {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    RemoveBackground,
    BotAction {
        message_id: String,
        action_id: String,
        value: Option<String>,
        title: String,
        detail: String,
        label: String,
        danger: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatMenuAction {
    TogglePin,
    ToggleMute,
    ClearMessages,
    DeleteConversation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsTab {
    General,
    Chat,
    Files,
    Accounts,
    Contacts,
    Tags,
    About,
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
            confirm: None,
            group_open: false,
            group_name: String::new(),
            group_members: Vec::new(),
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
            remark_editing: false,
            tag_input: String::new(),
            tag_editing: false,
            chat_bg_view: (720.0, 690.0),
            chat_search_open: false,
            chat_search: String::new(),
            download_attempted: HashSet::new(),
            open_after_download: HashSet::new(),
            member_lists: HashMap::new(),
            members_loading: HashSet::new(),
            new_member: String::new(),
            knocks: HashMap::new(),
            knocks_loading: HashSet::new(),
            join_open: false,
            join_topic_id: String::new(),
            join_message: String::new(),
            join_busy: false,
            join_lookup: None,
            join_error: None,
            settings_tag_edit: None,
            settings_tag_input: String::new(),
            notices: HashMap::new(),
            notice_expanded: HashSet::new(),
            contacts_open: false,
            contact_query: String::new(),
            contact_busy: false,
            contact_result: None,
            contact_error: None,
            settings_tab: SettingsTab::General,
            profile_mode: false,
            member_search: String::new(),
            media_scan: None,
            image_order: VecDeque::new(),
            topic_settings: HashMap::new(),
            profile_name_input: String::new(),
            profile_name_for: None,
            profile_updating: false,
            avatar_preview: HashMap::new(),
            account_switcher_open: false,
            tag_search: String::new(),
            list_width: 318.0,
            list_collapsed: false,
            list_drag: None,
            update_auto_started: false,
            update_checking: false,
            update_downloading: false,
            update_available: None,
            update_downloaded: None,
            update_error: None,
            update_uptodate: false,
            typing: HashMap::new(),
            typing_sent: HashMap::new(),
            sso_waiting: false,
            sso_auto_started: false,
            pending_urls: VecDeque::new(),
            pending_direct: None,
            pending_chat_action: None,
            bot_action_pending: HashSet::new(),
            bot_action_errors: HashMap::new(),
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
    chat_background_path: String,
    chat_bg_source: Option<Bitmap>,
    chat_bg_cover: Option<Bitmap>,
    chat_bg_cover_size: (u32, u32),
    tray: Option<Tray>,
    tray_tried: bool,
    tray_sig: Option<(u32, Lang)>,
    window_seen: bool,
    layout_dirty: bool,
    download_dir: String,
    notify_sound: bool,
    notify_sound_kind: String,
    notify_sound_path: String,
    telemetry_enabled: bool,
    update_auto_check: bool,
    last_notify_sound: Option<Instant>,
    instance: Option<SingleInstance>,
}

impl DesktopApp {
    pub fn new(instance: Option<SingleInstance>, initial_urls: Vec<String>) -> Self {
        let settings = platform::load_settings();
        let lang = Lang::from_code(&settings.lang);
        let theme = ThemeMode::from_code(&settings.theme);
        let include_demo = matches!(
            std::env::var("RESTDESK_DEMO").as_deref(),
            Ok("1") | Ok("true")
        );
        let chat_background_path = settings.chat_background.clone();
        let chat_bg_source = load_bitmap_path(&chat_background_path);
        let chat_bg_cover = chat_bg_source.clone();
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
        let boot = bootstrap::load();
        telemetry::configure(telemetry::Config::from_current(settings.telemetry_enabled));
        telemetry::install_panic_hook();
        telemetry::record(
            "app_start",
            serde_json::json!({"source": boot.source, "oem": boot.oem_name()}),
        );
        let mut ui = UiState::default();
        if settings.list_width.is_finite() && settings.list_width > 0.0 {
            ui.list_width = settings.list_width.clamp(220.0, 480.0);
        }
        ui.list_collapsed = settings.list_collapsed;
        ui.login_form.endpoint = boot.default_endpoint().to_string();
        ui.update_downloaded = update::load_pending();
        for url in initial_urls {
            ui.pending_urls.push_back(url);
        }
        Self {
            state,
            ui,
            service: None,
            pending_toasts: Vec::new(),
            recorder: None,
            record_started: Instant::now(),
            scroll_to_end: true,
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
            chat_background_path,
            chat_bg_source,
            chat_bg_cover,
            chat_bg_cover_size: (0, 0),
            tray: None,
            tray_tried: false,
            tray_sig: None,
            window_seen: false,
            layout_dirty: false,
            download_dir: settings.download_dir.clone(),
            notify_sound: settings.notify_sound,
            notify_sound_kind: settings.notify_sound_kind.clone(),
            notify_sound_path: settings.notify_sound_path.clone(),
            telemetry_enabled: settings.telemetry_enabled,
            update_auto_check: settings.update_auto_check,
            last_notify_sound: None,
            instance,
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
            chat_background: self.chat_background_path.clone(),
            list_width: self.ui.list_width,
            list_collapsed: self.ui.list_collapsed,
            download_dir: self.download_dir.clone(),
            notify_sound: self.notify_sound,
            notify_sound_kind: self.notify_sound_kind.clone(),
            notify_sound_path: self.notify_sound_path.clone(),
            telemetry_enabled: self.telemetry_enabled,
            update_auto_check: self.update_auto_check,
            active_account: self
                .state
                .accounts
                .get(self.state.active_account)
                .map(|a| a.id.clone()),
            accounts,
        };
        let _ = platform::save_settings(&settings);
    }

    fn prepare_chat_bg(&mut self, width: u32, height: u32) -> Option<Bitmap> {
        let source = self.chat_bg_source.as_ref()?;
        let width = width.clamp(64, 2048);
        let height = height.clamp(64, 2048);
        if self.chat_bg_cover_size != (width, height) || self.chat_bg_cover.is_none() {
            self.chat_bg_cover = Some(cover_bitmap(source, width, height));
            self.chat_bg_cover_size = (width, height);
        }
        self.chat_bg_cover.clone()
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
                self.ui.sso_waiting = false;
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
                self.state.accounts[index].id = key.clone();
                self.state.accounts[index].status = AccountStatus::Connecting;
                self.stop_voice();
                self.ui.search.clear();
                self.toast_later(t(lang, "added_account"), IconName::Check);
                self.persist();
                telemetry::record(
                    "login_success",
                    serde_json::json!({"endpoint": auth_endpoint_host(&self.state, &key)}),
                );
            }
            BackendEvent::LoginFailed { message } => {
                self.ui.login_busy = false;
                self.ui.sso_waiting = false;
                self.ui.login_error = Some(format!("{}: {}", t(lang, "login_failed"), message));
                telemetry::record("login_fail", serde_json::json!({"error": message}));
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
                        telemetry::record("account_reauth", serde_json::json!({"reason": reason}));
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
                    // Server snapshots are authoritative for pinned / muted / remark.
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
            BackendEvent::TopicNotice {
                account_id: _,
                topic_id,
                notice,
            } => match notice {
                Some(notice) => {
                    self.ui.notices.insert(topic_id, notice);
                }
                None => {
                    self.ui.notices.remove(&topic_id);
                    self.ui.notice_expanded.remove(&topic_id);
                }
            },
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
                if matches!(action.as_str(), "accept_knock" | "reject_knock") {
                    self.ui.knocks.remove(&topic_id);
                    self.ui.knocks_loading.remove(&topic_id);
                }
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
                let muted = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == account_id)
                    .and_then(|a| a.chat(&topic_id))
                    .is_some_and(|c| c.muted);
                if !muted {
                    self.trigger_notification_sound();
                }
                telemetry::record(
                    "message_received",
                    serde_json::json!({"mentioned": mentioned, "muted": muted}),
                );
            }
            BackendEvent::Typing {
                account_id,
                topic_id,
                user_id,
            } => {
                let own_id = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == account_id)
                    .and_then(|a| a.real.as_ref())
                    .map(|r| r.user_id.clone());
                if user_id.is_some() && user_id == own_id {
                    // Some deployments broadcast typing back to the sender.
                } else {
                    self.ui.typing.insert(
                        (account_id, topic_id),
                        TypingPeer {
                            user_id,
                            until: Instant::now() + Duration::from_secs(5),
                        },
                    );
                }
            }
            BackendEvent::FileReady {
                account_id,
                topic_id,
                message_id,
                path,
            } => {
                let mut is_image = false;
                let mut open_now = false;
                let mut file_name: Option<String> = None;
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
                                    file_name = Some(card.name.get(lang).to_string());
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if is_image {
                    if let Ok(bytes) = std::fs::read(&path) {
                        if let Ok(bitmap) = decode_bitmap(&bytes) {
                            self.ui.insert_image(message_id.clone(), bitmap);
                        }
                    }
                }
                if open_now && self.ui.open_after_download.remove(&message_id) {
                    let mut final_path = path.clone();
                    if let Some(name) = file_name {
                        match self.save_downloaded_file(&path, &name) {
                            Ok(saved) => {
                                final_path = saved;
                                self.toast_later(
                                    format!("{} {}", t(lang, "file_saved"), final_path.display()),
                                    IconName::Check,
                                );
                                if let Some(message) = self
                                    .state
                                    .active_chat_mut()
                                    .and_then(|chat| chat.message_mut(&message_id))
                                {
                                    if let MessageKind::File(card) = &mut message.kind {
                                        card.source = FileSource::Local(final_path.clone());
                                    }
                                }
                            }
                            Err(error) => {
                                self.toast_later(
                                    format!("{}: {error}", t(lang, "file_saved")),
                                    IconName::Info,
                                );
                            }
                        }
                    }
                    self.pending_open_files.push(final_path);
                }
            }
            BackendEvent::DownloadFailed {
                message_id, reason, ..
            } => {
                self.ui.open_after_download.remove(&message_id);
                telemetry::record("download_failed", serde_json::json!({"error": reason}));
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
                    self.ui.insert_image(chat_id.clone(), bitmap);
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
                telemetry::record("send_failed", serde_json::json!({"error": reason}));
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
            BackendEvent::GroupKnocks {
                account_id: _,
                topic_id,
                knocks,
            } => {
                self.ui.knocks_loading.remove(&topic_id);
                self.ui.knocks.insert(topic_id, knocks);
            }
            BackendEvent::TopicLookup {
                account_id: _,
                topic_id,
                info,
                error,
            } => {
                self.ui.join_busy = false;
                self.ui.join_topic_id = topic_id;
                match info {
                    Some(info) => {
                        self.ui.join_lookup = Some((info.name, info.members));
                        self.ui.join_error = None;
                    }
                    None => {
                        self.ui.join_lookup = None;
                        self.ui.join_error = Some(t(lang, "join_lookup_failed").to_string());
                        let _ = error;
                    }
                }
            }
            BackendEvent::JoinFinished {
                account_id,
                topic_id,
                ok,
                error,
            } => {
                self.ui.join_busy = false;
                if ok {
                    self.ui.join_open = false;
                    self.ui.join_topic_id.clear();
                    self.ui.join_message.clear();
                    self.ui.join_lookup = None;
                    self.ui.join_error = None;
                    self.ui.member_lists.remove(&topic_id);
                    self.ui.knocks.remove(&topic_id);
                    self.ui.knocks_loading.remove(&topic_id);
                    if let Some(service) = &self.service {
                        service.group_action(
                            &account_id,
                            &topic_id,
                            crate::backend::GroupAction::LoadMembers,
                        );
                        if self
                            .state
                            .active_chat()
                            .is_some_and(|chat| chat.topic_id == topic_id)
                        {
                            service.open_chat(&account_id, &topic_id);
                        }
                    }
                    self.toast_later(t(lang, "join_sent"), IconName::Check);
                } else {
                    self.ui.join_error = Some(format!("{}: {error}", t(lang, "join_failed")));
                }
            }
            BackendEvent::ChatCleared {
                account_id,
                topic_id,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                        for message in chat.messages.drain(..) {
                            self.ui.loaded_images.remove(&message.id);
                        }
                        chat.preview = L::same("");
                        chat.time = L::same("");
                        chat.reply_to = None;
                        chat.unread = 0;
                    }
                }
                self.cancel_selection();
                self.toast_later(t(lang, "clear_messages_done"), IconName::Check);
            }
            BackendEvent::ChatRemoved {
                account_id,
                topic_id,
            } => {
                if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
                    if let Some(index) = account.chats.iter().position(|c| c.topic_id == topic_id) {
                        let removed = account.chats.remove(index);
                        for message in &removed.messages {
                            self.ui.loaded_images.remove(&message.id);
                        }
                        if account.active_chat.as_deref() == Some(removed.id.as_str()) {
                            account.active_chat = account.chats.first().map(|c| c.id.clone());
                        }
                    }
                }
                self.ui.member_lists.remove(&topic_id);
                self.ui.knocks.remove(&topic_id);
                self.ui.knocks_loading.remove(&topic_id);
                self.ui.remark_for = None;
                self.ui.remark_editing = false;
                self.ui.tag_editing = false;
                self.cancel_selection();
                if matches!(
                    self.ui.confirm,
                    Some(ConfirmAction::DeleteConversation { .. })
                ) {
                    self.ui.confirm = None;
                }
                self.toast_later(t(lang, "chat_deleted"), IconName::Check);
            }
            BackendEvent::DirectChatReady {
                account_id,
                user_id,
                chat,
            } => {
                let topic = chat.topic_id.clone();
                let chat_id = chat.id.clone();
                self.state.upsert_chat(&account_id, chat);
                if self.state.active_account().id == account_id {
                    let _ = self.state.select_chat(&chat_id);
                    self.cancel_selection();
                    self.ui.remark_for = None;
                    self.ui.member_search.clear();
                    self.scroll_to_end = true;
                    self.open_active_real_if_needed();
                    if let Some(service) = &self.service {
                        service.open_chat(&account_id, &topic);
                    }
                }
                if self.ui.pending_direct.as_ref().is_some_and(|pending| {
                    pending.account_id == account_id
                        && pending.target.eq_ignore_ascii_case(&user_id)
                }) {
                    if let Some(pending) = self.ui.pending_direct.take() {
                        self.ui.pending_chat_action = Some((chat_id.clone(), pending.kind));
                    }
                }
                self.ui.contacts_open = false;
                self.ui.profile_mode = false;
            }
            BackendEvent::UserLookup {
                account_id: _,
                user_id,
                profile,
                error,
            } => {
                self.ui.contact_busy = false;
                self.ui.contact_query = user_id;
                match profile {
                    Some(profile) => {
                        self.ui.contact_result = Some(profile);
                        self.ui.contact_error = None;
                    }
                    None => {
                        self.ui.contact_result = None;
                        self.ui.contact_error = Some(
                            error.unwrap_or_else(|| t(lang, "contact_lookup_failed").to_string()),
                        );
                    }
                }
            }
            BackendEvent::ContactUpdated {
                account_id: _,
                user_id,
                is_contact,
                error,
            } => {
                self.ui.contact_busy = false;
                if let Some(error) = error {
                    let lower = error.to_ascii_lowercase();
                    let message = if lower.contains("forbid")
                        || lower.contains("not allow")
                        || lower.contains("disabled")
                    {
                        t(lang, "contact_not_allowed").to_string()
                    } else {
                        error
                    };
                    self.ui.contact_error = Some(message.clone());
                    self.toast_later(message, IconName::Info);
                } else {
                    self.ui.contact_error = None;
                    if let Some(result) = self.ui.contact_result.as_mut() {
                        if result.user_id == user_id {
                            result.is_contact = is_contact;
                        }
                    }
                    self.toast_later(
                        t(
                            lang,
                            if is_contact {
                                "contact_added"
                            } else {
                                "contact_removed"
                            },
                        ),
                        IconName::Check,
                    );
                }
            }
            BackendEvent::TopicSettings {
                account_id: _,
                topic_id,
                settings,
            } => {
                self.ui.topic_settings.insert(topic_id, settings);
            }
            BackendEvent::ProfileUpdated {
                account_id,
                display_name,
                avatar_url,
                error,
            } => {
                self.ui.profile_updating = false;
                if let Some(error) = error {
                    self.toast_later(
                        format!("{}: {error}", t(lang, "profile_update_failed")),
                        IconName::Info,
                    );
                } else {
                    if let Some(account) =
                        self.state.accounts.iter_mut().find(|a| a.id == account_id)
                    {
                        if let Some(name) = display_name {
                            account.name = L::same(name);
                            let initial = account
                                .name
                                .get(lang)
                                .chars()
                                .next()
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "?".into());
                            account.initials = L::same(initial);
                        }
                        if let Some(url) = avatar_url {
                            account.avatar_url = url;
                        }
                    }
                    self.ui.profile_name_for = None;
                    self.persist();
                    self.toast_later(t(lang, "profile_saved"), IconName::Check);
                }
            }
            BackendEvent::UpdateChecked {
                manual,
                outcome,
                error,
            } => {
                self.ui.update_checking = false;
                if let Some(error) = error {
                    self.ui.update_error = Some(error.clone());
                    self.ui.update_uptodate = false;
                    telemetry::record(
                        "update_check_failed",
                        serde_json::json!({"manual": manual, "error": error}),
                    );
                    if manual {
                        self.toast_later(
                            format!("{}: {error}", t(lang, "update_failed")),
                            IconName::Info,
                        );
                    }
                } else if let Some(outcome) = outcome {
                    match outcome {
                        UpdateCheckOutcome::UpToDate { current } => {
                            self.ui.update_available = None;
                            self.ui.update_uptodate = true;
                            self.ui.update_error = None;
                            telemetry::record(
                                "update_check",
                                serde_json::json!({"manual": manual, "status": "up_to_date", "current": current}),
                            );
                            if manual {
                                self.toast_later(t(lang, "update_uptodate"), IconName::Check);
                            }
                        }
                        UpdateCheckOutcome::Available { info, forced } => {
                            telemetry::record(
                                "update_available",
                                serde_json::json!({"manual": manual, "version": info.version, "forced": forced}),
                            );
                            self.ui.update_available = Some((info, forced));
                            self.ui.update_downloaded = None;
                            self.ui.update_uptodate = false;
                            self.ui.update_error = None;
                        }
                        UpdateCheckOutcome::NotConfigured => {
                            self.ui.update_available = None;
                            self.ui.update_error = None;
                            if manual {
                                self.toast_later(t(lang, "update_not_configured"), IconName::Info);
                            }
                        }
                    }
                }
            }
            BackendEvent::UpdateDownloaded { pending } => {
                self.ui.update_downloading = false;
                self.ui.update_error = None;
                self.ui.update_available = None;
                telemetry::record(
                    "update_downloaded",
                    serde_json::json!({"version": pending.version, "forced": pending.forced}),
                );
                self.ui.update_downloaded = Some(pending);
                self.toast_later(t(lang, "update_downloaded"), IconName::Check);
            }
            BackendEvent::UpdateDownloadFailed { version, error } => {
                self.ui.update_downloading = false;
                self.ui.update_error = Some(error.clone());
                telemetry::record(
                    "update_download_failed",
                    serde_json::json!({"version": version, "error": error}),
                );
                self.toast_later(
                    format!("{}: {error}", t(lang, "update_download_failed")),
                    IconName::Info,
                );
            }
            BackendEvent::OAuthToken {
                endpoint,
                token,
                email,
                display_name,
            } => {
                self.ui.sso_waiting = false;
                self.ui.login_error = None;
                self.ui.login_form.endpoint = endpoint.clone();
                if !email.trim().is_empty() {
                    self.ui.login_form.email = email.clone();
                }
                let _ = display_name;
                self.ui.login_form.token = token.clone();
                telemetry::record(
                    "sso_token",
                    serde_json::json!({"endpoint": url_host(&endpoint)}),
                );
                if let Some(service) = &self.service {
                    service.login(endpoint, email, String::new(), token);
                } else {
                    self.ui.login_busy = false;
                    self.ui.login_error = Some(format!(
                        "{}: {}",
                        t(lang, "sso_failed"),
                        t(lang, "backend_not_ready")
                    ));
                }
            }
            BackendEvent::OAuthFailed { error } => {
                self.ui.login_busy = false;
                self.ui.sso_waiting = false;
                self.ui.login_error = Some(format!("{}: {error}", t(lang, "sso_failed")));
                telemetry::record("sso_failed", serde_json::json!({"error": error}));
                self.toast_later(
                    format!("{}: {error}", t(lang, "sso_failed")),
                    IconName::Info,
                );
            }
            BackendEvent::BotActionDone {
                message_id,
                action_id,
                label,
                actor,
                error,
            } => {
                let key = (message_id.clone(), action_id.clone());
                self.ui.bot_action_pending.remove(&key);
                let error_key = format!("{message_id}:{action_id}");
                if let Some(error) = error {
                    self.ui.bot_action_errors.insert(error_key, error.clone());
                    self.toast_later(
                        format!("{}: {error}", t(lang, "bot_action_failed")),
                        IconName::Info,
                    );
                    telemetry::record(
                        "bot_action_failed",
                        serde_json::json!({"message_id": message_id, "action_id": action_id, "error": error}),
                    );
                } else {
                    self.ui.bot_action_errors.remove(&error_key);
                    let note = if actor.trim().is_empty() {
                        label.clone()
                    } else {
                        format!("{} · {}", label, actor)
                    };
                    for account in &mut self.state.accounts {
                        for chat in &mut account.chats {
                            if let Some(message) = chat.message_mut(&message_id) {
                                if let MessageKind::BotCard(card) = &mut message.kind {
                                    card.mark_resolved(&action_id, note.clone());
                                }
                            }
                        }
                    }
                    self.toast_later(
                        format!("{}: {}", t(lang, "bot_action_done"), label),
                        IconName::Check,
                    );
                }
            }
            BackendEvent::OperationFailed { message } => {
                self.ui.join_busy = false;
                self.ui.contact_busy = false;
                self.ui.profile_updating = false;
                self.toast_later(message, IconName::Info);
            }
        }
    }

    fn trigger_notification_sound(&mut self) {
        if !self.notify_sound {
            return;
        }
        let now = Instant::now();
        if self
            .last_notify_sound
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(700))
        {
            return;
        }
        self.last_notify_sound = Some(now);
        let kind = self.notify_sound_kind.clone();
        let custom = self.notify_sound_path.clone();
        let _ = std::thread::Builder::new()
            .name("restsend-notify-sound".into())
            .spawn(move || {
                if let Err(error) = crate::audio::play_notification_sound(&kind, &custom) {
                    eprintln!("restsend-desktop: notification sound failed: {error}");
                }
            });
    }

    fn maybe_auto_update_check(&mut self) {
        if self.ui.update_auto_started {
            return;
        }
        self.ui.update_auto_started = true;
        let boot = bootstrap::load();
        if !self.update_auto_check || !boot.update_check_on_startup() {
            return;
        }
        let url = boot.update_url().to_string();
        if url.is_empty() {
            return;
        }
        if let Some(service) = &self.service {
            self.ui.update_checking = true;
            self.ui.update_error = None;
            self.ui.update_uptodate = false;
            service.check_update(&url, false);
        }
    }

    fn maybe_auto_sso(&mut self, ui: &mut Ui<'_>) {
        if self.ui.sso_auto_started || !self.state.accounts.is_empty() {
            return;
        }
        let boot = bootstrap::load();
        if !boot.sso_auto_login()
            || boot.oauth_config().is_none()
            || self.ui.login_busy
            || self.ui.sso_waiting
            || !self.ui.pending_urls.is_empty()
        {
            return;
        }
        self.ui.sso_auto_started = true;
        let endpoint = self.ui.login_form.endpoint.trim().to_string();
        self.start_sso_login(ui, &endpoint);
    }

    fn start_sso_login(&mut self, ui: &mut Ui<'_>, endpoint: &str) {
        let lang = self.state.lang;
        let boot = bootstrap::load();
        match oauth::begin_login(boot, endpoint) {
            Ok(started) => {
                if let Err(error) = oauth::save_pending(&started.pending) {
                    let message = format!("{}: {error}", t(lang, "sso_failed"));
                    self.ui.login_error = Some(message.clone());
                    self.toast_later(message, IconName::Info);
                    return;
                }
                open_url_external(ui, &started.authorize_url);
                self.ui.sso_waiting = true;
                self.ui.login_error = None;
                telemetry::record(
                    "sso_start",
                    serde_json::json!({"endpoint": url_host(&started.pending.endpoint)}),
                );
            }
            Err(error) => {
                let message = format!("{}: {error}", t(lang, "sso_failed"));
                self.ui.login_error = Some(message.clone());
                self.toast_later(message, IconName::Info);
                telemetry::record("sso_start_failed", serde_json::json!({"error": error}));
            }
        }
    }

    fn handle_oauth_callback(&mut self, _ui: &mut Ui<'_>, url: &str) {
        let lang = self.state.lang;
        match oauth::take_callback(url) {
            Ok(grant) => {
                self.ui.sso_waiting = false;
                self.ui.login_busy = true;
                self.ui.login_error = None;
                let request = grant.pending.into_exchange(grant.code);
                telemetry::record(
                    "sso_callback",
                    serde_json::json!({"endpoint": url_host(&request.endpoint)}),
                );
                if let Some(service) = &self.service {
                    service.oauth_exchange(request);
                } else {
                    self.ui.login_busy = false;
                    self.ui.login_error = Some(format!(
                        "{}: {}",
                        t(lang, "sso_failed"),
                        t(lang, "backend_not_ready")
                    ));
                }
            }
            Err(error) => {
                self.ui.sso_waiting = false;
                self.ui.login_busy = false;
                let message = format!("{}: {error}", t(lang, "sso_failed"));
                self.ui.login_error = Some(message.clone());
                telemetry::record("sso_callback_failed", serde_json::json!({"error": error}));
                self.toast_later(message, IconName::Info);
            }
        }
    }

    fn process_pending_urls(&mut self, ui: &mut Ui<'_>) {
        let urls: Vec<String> = self.ui.pending_urls.drain(..).collect();
        for url in urls {
            match urlhandler::parse(&url) {
                Ok(Some(action)) => self.execute_url_action(ui, action),
                Ok(None) => {}
                Err(error) => {
                    let lang = self.state.lang;
                    self.toast_later(
                        format!("{}: {error}", t(lang, "url_action_failed")),
                        IconName::Info,
                    );
                }
            }
        }
    }

    fn execute_pending_chat_action(&mut self, ui: &mut Ui<'_>) {
        let Some((chat_id, kind)) = self.ui.pending_chat_action.take() else {
            return;
        };
        self.run_chat_target_action(ui, &chat_id, kind);
    }

    fn execute_url_action(&mut self, ui: &mut Ui<'_>, action: UrlAction) {
        match action {
            UrlAction::OAuthCallback { url } => self.handle_oauth_callback(ui, &url),
            UrlAction::Settings { tab } => {
                let target = match tab.as_deref() {
                    Some("chat") => SettingsTab::Chat,
                    Some("files") => SettingsTab::Files,
                    Some("accounts") => SettingsTab::Accounts,
                    Some("contacts") => SettingsTab::Contacts,
                    Some("tags") => SettingsTab::Tags,
                    Some("about") => SettingsTab::About,
                    _ => SettingsTab::General,
                };
                self.ui.settings_tab = target;
                self.ui.settings_open = true;
            }
            UrlAction::Search { query } => {
                self.state.filter = Filter::All;
                self.state.kind_filter = None;
                self.state.tag_filter = None;
                self.ui.search = query;
                self.ui.focus_search = true;
                self.ui.list_collapsed = false;
            }
            UrlAction::Login => {
                if self.state.accounts.is_empty() {
                    self.ui.login_error = None;
                    if self.ui.sso_waiting {
                        let endpoint = self.ui.login_form.endpoint.clone();
                        self.start_sso_login(ui, &endpoint);
                    }
                } else {
                    self.ui.login_open = true;
                    self.ui.login_error = None;
                }
            }
            UrlAction::Send {
                account,
                target,
                topic,
                text,
            } => self.execute_chat_url_action(
                ui,
                account,
                target,
                topic,
                PendingDirectKind::Send(text),
            ),
            UrlAction::Compose {
                account,
                target,
                topic,
                text,
            } => self.execute_chat_url_action(
                ui,
                account,
                target,
                topic,
                PendingDirectKind::Compose(text),
            ),
            UrlAction::Chat {
                account,
                target,
                topic,
            } => self.execute_chat_url_action(ui, account, target, topic, PendingDirectKind::Open),
        }
    }

    fn find_account_index(&self, query: &str) -> Option<usize> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.state.accounts.iter().position(|account| {
            account.id.to_ascii_lowercase() == needle
                || account
                    .real
                    .as_ref()
                    .is_some_and(|real| real.user_id.to_ascii_lowercase() == needle)
                || account.name.zh.to_ascii_lowercase() == needle
                || account.name.en.to_ascii_lowercase() == needle
        })
    }

    fn find_chat_for_url_target(
        &self,
        account_index: usize,
        target: Option<&str>,
        topic: Option<&str>,
    ) -> Option<String> {
        let account = self.state.accounts.get(account_index)?;
        if let Some(topic) = topic.map(str::trim).filter(|s| !s.is_empty()) {
            return account
                .chats
                .iter()
                .find(|chat| chat.topic_id == topic || chat.id == topic)
                .map(|chat| chat.id.clone());
        }
        let needle = target.map(str::trim).filter(|s| !s.is_empty())?;
        let lower = needle.to_ascii_lowercase();
        account
            .chats
            .iter()
            .find(|chat| {
                chat.id.eq_ignore_ascii_case(needle)
                    || chat.topic_id.eq_ignore_ascii_case(needle)
                    || chat.topic_id.split(':').any(|part| {
                        part.eq_ignore_ascii_case(needle)
                            || part
                                .split('@')
                                .next()
                                .is_some_and(|v| v.eq_ignore_ascii_case(needle))
                    })
                    || chat.name.zh.eq_ignore_ascii_case(needle)
                    || chat.name.en.eq_ignore_ascii_case(needle)
                    || chat.remark.as_ref().is_some_and(|r| {
                        r.zh.eq_ignore_ascii_case(needle) || r.en.eq_ignore_ascii_case(needle)
                    })
                    || chat.display_name(Lang::Zh).to_ascii_lowercase() == lower
                    || chat.display_name(Lang::En).to_ascii_lowercase() == lower
            })
            .map(|chat| chat.id.clone())
    }

    fn execute_chat_url_action(
        &mut self,
        ui: &mut Ui<'_>,
        account: Option<String>,
        target: Option<String>,
        topic: Option<String>,
        kind: PendingDirectKind,
    ) {
        let lang = self.state.lang;
        let account_index = match account.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(query) => match self.find_account_index(query) {
                Some(index) => index,
                None => {
                    self.toast_later(t(lang, "url_account_not_found"), IconName::Info);
                    return;
                }
            },
            None => self.state.active_account,
        };
        if self.state.accounts.is_empty() {
            self.toast_later(t(lang, "url_login_required"), IconName::Info);
            return;
        }
        if account_index != self.state.active_account {
            self.switch_account_ui(account_index);
        }
        let account_id = self.state.active_account().id.clone();
        let is_real = self.state.active_account().real.is_some();
        if let Some(chat_id) =
            self.find_chat_for_url_target(account_index, target.as_deref(), topic.as_deref())
        {
            self.run_chat_target_action(ui, &chat_id, kind);
            return;
        }
        if let Some(raw_topic) = topic.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let _ = raw_topic;
            self.toast_later(t(lang, "url_chat_not_found"), IconName::Info);
            return;
        }
        if let Some(target) = target.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let valid_user_id = target.len() <= 191
                && !target.is_empty()
                && !target.chars().any(|c| c.is_control() || c.is_whitespace());
            if is_real && valid_user_id {
                if let Some(service) = &self.service {
                    service.open_direct_chat(&account_id, target);
                    self.ui.pending_direct = Some(PendingDirectAction {
                        account_id,
                        target: target.to_string(),
                        kind,
                        created: Instant::now(),
                    });
                    return;
                }
            }
            self.toast_later(t(lang, "url_chat_not_found"), IconName::Info);
            return;
        }
        // No target: act on the currently selected conversation.
        if let Some(chat_id) = self.state.active_chat().map(|chat| chat.id.clone()) {
            self.run_chat_target_action(ui, &chat_id, kind);
        } else {
            self.toast_later(t(lang, "url_chat_not_found"), IconName::Info);
        }
    }

    fn run_chat_target_action(&mut self, ui: &mut Ui<'_>, chat_id: &str, kind: PendingDirectKind) {
        let lang = self.state.lang;
        self.select_chat_ui(chat_id);
        match kind {
            PendingDirectKind::Open => {}
            PendingDirectKind::Compose(text) => {
                self.state.set_draft(text);
            }
            PendingDirectKind::Send(text) => {
                if text.trim().is_empty() {
                    self.toast_later(t(lang, "url_message_empty"), IconName::Info);
                    return;
                }
                if let Some(sent) = self.state.send_text(&text) {
                    self.scroll_to_end = true;
                    self.publish_demo_or_local(ui, &sent);
                    self.toast_later(t(lang, "url_message_sent"), IconName::Check);
                } else {
                    self.toast_later(t(lang, "url_chat_not_found"), IconName::Info);
                }
            }
        }
    }

    fn downloads_directory(&self) -> std::path::PathBuf {
        platform::resolve_download_dir(&self.download_dir)
    }

    fn save_downloaded_file(
        &self,
        source: &std::path::Path,
        name: &str,
    ) -> Result<std::path::PathBuf, String> {
        platform::export_to_directory(&self.downloads_directory(), source, name)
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
        let active_chat_id = account.active_chat.clone();
        let pending: Vec<Message> = chat
            .messages
            .iter()
            .filter(|m| m.status == Some(MessageStatus::Sending))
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
        let mut local_images: Vec<(String, PathBuf)> = Vec::new();
        for message in &chat.messages {
            if let MessageKind::Image(card) = &message.kind {
                if let ImageSource::File(path) = &card.source {
                    if path.exists() && !self.ui.loaded_images.contains_key(&message.id) {
                        local_images.push((message.id.clone(), path.clone()));
                    }
                }
            }
        }
        let chat_id = chat.id.clone();
        if previous_reply.is_some()
            && !chat
                .messages
                .iter()
                .any(|m| Some(&m.id) == previous_reply.as_ref())
        {
            chat.reply_to = None;
        }
        if is_active_account && active_chat_id.as_deref() == Some(chat_id.as_str()) {
            chat.unread = 0;
        }
        for (id, path) in local_images {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(bitmap) = decode_bitmap(&bytes) {
                    self.ui.insert_image(id, bitmap);
                }
            }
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
        self.ui
            .typing
            .remove(&(account_id.to_string(), topic_id.to_string()));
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
                    tag: None,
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

    fn retry_message(&mut self, ui: &mut Ui<'_>, id: &str) {
        let lang = self.state.lang;
        let Some((account_id, topic_id, is_real, message)) = (|| {
            let account = self.state.active_account();
            let chat = self.state.active_chat()?;
            let message = chat.message(id)?.clone();
            Some((
                account.id.clone(),
                chat.topic_id.clone(),
                account.real.is_some(),
                message,
            ))
        })() else {
            return;
        };
        if !is_real {
            if let Some(message) = self
                .state
                .active_chat_mut()
                .and_then(|chat| chat.message_mut(id))
            {
                message.status = Some(MessageStatus::Sent);
            }
            return;
        }
        let quote_id = message.quote.as_ref().and_then(|q| q.reply_id.clone());
        if let Some(message) = self
            .state
            .active_chat_mut()
            .and_then(|chat| chat.message_mut(id))
        {
            message.status = Some(MessageStatus::Sending);
        }
        let mut failed = false;
        if let Some(service) = &self.service {
            match &message.kind {
                MessageKind::Text { text } => {
                    service.send_text(&account_id, &topic_id, id, text.get(lang), quote_id);
                }
                MessageKind::Image(card) => match &card.source {
                    ImageSource::File(path) if path.exists() => {
                        service.send_image(&account_id, &topic_id, id, path.clone(), quote_id);
                    }
                    _ => failed = true,
                },
                MessageKind::File(card) => match &card.source {
                    FileSource::Local(path) if path.exists() => {
                        service.send_file(&account_id, &topic_id, id, path.clone(), quote_id);
                    }
                    _ => failed = true,
                },
                MessageKind::Voice(card) => match &card.source {
                    VoiceSource::File(path) if path.exists() => {
                        service.send_voice(
                            &account_id,
                            &topic_id,
                            id,
                            path.clone(),
                            card.duration_secs,
                        );
                    }
                    _ => failed = true,
                },
                _ => failed = true,
            }
        } else {
            failed = true;
        }
        if failed {
            if let Some(message) = self
                .state
                .active_chat_mut()
                .and_then(|chat| chat.message_mut(id))
            {
                message.status = Some(MessageStatus::Failed);
            }
            ui.toast(t(lang, "retry_unavailable"));
        } else {
            self.scroll_to_end = true;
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
        let Some(chat) = self.state.active_chat() else {
            return;
        };
        if chat.messages.is_empty() {
            return;
        }
        // Scanning a long history and formatting keys every frame is costly.
        // Only rescan when the visible conversation or its message count changes.
        let scan_key = (account_id.clone(), chat.id.clone(), chat.messages.len());
        if self.ui.media_scan.as_ref() == Some(&scan_key) {
            return;
        }
        self.ui.media_scan = Some(scan_key);
        let topic_id = chat.topic_id.clone();
        let mut requests: Vec<(String, String)> = Vec::new();
        // Prefer recent media and cap a batch so opening a huge history does not
        // launch hundreds of network tasks at once.
        for message in chat.messages.iter().rev() {
            if requests.len() >= 48 {
                break;
            }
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
            for (message_id, url) in requests.into_iter().rev() {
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
        self.scroll_to_end = true;
        self.ui.insert_image(sent.local_id.clone(), bitmap);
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

    fn execute_bot_action(
        &mut self,
        ui: &mut Ui<'_>,
        message_id: String,
        action_id: String,
        value: Option<String>,
    ) {
        let lang = self.state.lang;
        let card = self
            .state
            .active_chat()
            .and_then(|chat| chat.message(&message_id))
            .and_then(|message| match &message.kind {
                MessageKind::BotCard(card) => Some(card.clone()),
                _ => None,
            });
        let Some(card) = card else {
            return;
        };
        if card.is_resolved() {
            return;
        }
        let Some(action) = card.action(&action_id).cloned() else {
            return;
        };
        if action.action_type == "url" {
            if let Some(url) = action.url.as_deref() {
                open_url_external(ui, url);
            }
            return;
        }
        let key = (message_id.clone(), action_id.clone());
        if self.ui.bot_action_pending.contains(&key) {
            return;
        }
        let account_id = self.state.active_account().id.clone();
        let is_real = self.state.active_account().real.is_some();
        let topic_id = self
            .state
            .active_chat()
            .map(|chat| chat.topic_id.clone())
            .unwrap_or_default();
        if is_real {
            if let Some(service) = &self.service {
                self.ui.bot_action_pending.insert(key);
                self.ui
                    .bot_action_errors
                    .remove(&format!("{message_id}:{action_id}"));
                service.bot_action(
                    &account_id,
                    &topic_id,
                    &message_id,
                    &action_id,
                    value.or_else(|| action.value.clone()),
                );
            } else {
                ui.toast(t(lang, "bot_action_failed"));
            }
        } else {
            let label = action.label.get(lang).to_string();
            for account in &mut self.state.accounts {
                for chat in &mut account.chats {
                    if let Some(message) = chat.message_mut(&message_id) {
                        if let MessageKind::BotCard(card) = &mut message.kind {
                            card.mark_resolved(&action_id, "");
                        }
                    }
                }
            }
            ui.toast(format!("{}: {}", t(lang, "bot_action_done"), label));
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
                    MessageKind::Text { text } | MessageKind::Markdown { text } => {
                        ui.copy_text(text.get(lang))
                    }
                    MessageKind::BotCard(card) => ui.copy_text(card.title.get(lang)),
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
            MsgAction::Retry(id) => {
                self.retry_message(ui, &id);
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
                    FileSource::Local(path) if path.exists() => {
                        let card_name = card.name.get(lang).to_string();
                        match self.save_downloaded_file(path, &card_name) {
                            Ok(saved) => {
                                if let Some(message) = self
                                    .state
                                    .active_chat_mut()
                                    .and_then(|chat| chat.message_mut(&id))
                                {
                                    if let MessageKind::File(card) = &mut message.kind {
                                        card.source = FileSource::Local(saved.clone());
                                    }
                                }
                                ui.toast(format!("{} {}", t(lang, "file_saved"), saved.display()));
                                open_path_external(ui, &saved);
                            }
                            Err(error) => {
                                ui.toast(format!("{}: {error}", t(lang, "file_saved")));
                            }
                        }
                    }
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
            MsgAction::OpenUrl(url) => {
                open_url_external(ui, &url);
            }
            MsgAction::BotAction {
                message_id,
                action_id,
                value,
            } => {
                let card = self
                    .state
                    .active_chat()
                    .and_then(|chat| chat.message(&message_id))
                    .and_then(|message| match &message.kind {
                        MessageKind::BotCard(card) => Some(card.clone()),
                        _ => None,
                    });
                let Some(card) = card else {
                    return;
                };
                if card.is_resolved() {
                    return;
                }
                let Some(action) = card.action(&action_id).cloned() else {
                    return;
                };
                if action.action_type == "url" {
                    if let Some(url) = action.url.as_deref() {
                        open_url_external(ui, url);
                    }
                    return;
                }
                if let Some(confirm) = &action.confirm {
                    self.ui.confirm = Some(ConfirmAction::BotAction {
                        message_id,
                        action_id,
                        value,
                        title: card.title.get(lang).to_string(),
                        detail: confirm.get(lang).to_string(),
                        label: action.label.get(lang).to_string(),
                        danger: action.style == "danger",
                    });
                    return;
                }
                self.execute_bot_action(ui, message_id, action_id, value);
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
    Retry(String),
    OpenUrl(String),
    BotAction {
        message_id: String,
        action_id: String,
        value: Option<String>,
    },
}

enum PrefAction {
    TogglePin(String),
    ToggleMute(String),
    SaveRemark(String),
    SaveTag(String),
}

enum GroupUiAction {
    Add(String),
    Remove(String),
    SetAdmin { user_id: String, admin: bool },
    Transfer(String),
    Leave,
    Dismiss,
    AcceptKnock(String),
    RejectKnock(String),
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
        MessageKind::Markdown { text } => Some(
            text.get(lang)
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .trim_start_matches('#')
                .trim()
                .to_string(),
        ),
        MessageKind::BotCard(card) => Some(card.title.get(lang).to_string()),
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

fn load_bitmap_path(path: &str) -> Option<Bitmap> {
    if path.trim().is_empty() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    decode_bitmap(&bytes).ok()
}

/// Center-crops and scales `source` to cover `target_w × target_h` without
/// stretching. Background images are only resized when the view changes.
fn cover_bitmap(source: &Bitmap, target_w: u32, target_h: u32) -> Bitmap {
    let (sw, sh) = source.size();
    let sw = sw.max(1);
    let sh = sh.max(1);
    let tw = target_w.max(1);
    let th = target_h.max(1);
    let source_aspect = sw as f32 / sh as f32;
    let target_aspect = tw as f32 / th as f32;
    let (crop_w, crop_h) = if source_aspect > target_aspect {
        (sh as f32 * target_aspect, sh as f32)
    } else {
        (sw as f32, sw as f32 / target_aspect)
    };
    let x0 = (sw as f32 - crop_w) / 2.0;
    let y0 = (sh as f32 - crop_h) / 2.0;
    let rgba = source.rgba();
    let mut out = vec![0u8; tw as usize * th as usize * 4];
    let pixel = |x: usize, y: usize| -> [f32; 4] {
        let at = (y * sw as usize + x) * 4;
        [
            rgba[at] as f32,
            rgba[at + 1] as f32,
            rgba[at + 2] as f32,
            rgba[at + 3] as f32,
        ]
    };
    for ty in 0..th {
        let sy = (y0 + (ty as f32 + 0.5) / th as f32 * crop_h - 0.5).clamp(0.0, (sh - 1) as f32);
        let sy0 = sy.floor() as usize;
        let sy1 = (sy0 + 1).min(sh as usize - 1);
        let fy = sy - sy0 as f32;
        for tx in 0..tw {
            let sx =
                (x0 + (tx as f32 + 0.5) / tw as f32 * crop_w - 0.5).clamp(0.0, (sw - 1) as f32);
            let sx0 = sx.floor() as usize;
            let sx1 = (sx0 + 1).min(sw as usize - 1);
            let fx = sx - sx0 as f32;
            let p00 = pixel(sx0, sy0);
            let p10 = pixel(sx1, sy0);
            let p01 = pixel(sx0, sy1);
            let p11 = pixel(sx1, sy1);
            let at = ((ty * tw + tx) * 4) as usize;
            for c in 0..4 {
                let top = p00[c] * (1.0 - fx) + p10[c] * fx;
                let bottom = p01[c] * (1.0 - fx) + p11[c] * fx;
                out[at + c] = (top * (1.0 - fy) + bottom * fy).round() as u8;
            }
        }
    }
    Bitmap::from_rgba(tw, th, out).unwrap_or_else(|| source.clone())
}

fn url_host(raw: &str) -> String {
    reqwest::Url::parse(raw.trim())
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
}

fn auth_endpoint_host(state: &AppState, account_id: &str) -> String {
    let raw = state
        .accounts
        .iter()
        .find(|a| a.id == account_id)
        .and_then(|a| a.real.as_ref())
        .map(|r| r.endpoint.as_str())
        .unwrap_or_default();
    reqwest::Url::parse(raw)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
}

fn open_url_external(ui: &mut Ui<'_>, raw: &str) {
    let url = raw.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if result.is_err() {
        ui.toast(url);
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

pub fn app_icon() -> Bitmap {
    if let Some(bytes) = bootstrap::load().oem_icon_bytes() {
        if let Ok(bitmap) = Bitmap::from_png(&bytes) {
            return bitmap;
        }
    }
    Bitmap::from_png(include_bytes!("../../../desktop/assets/icon.png"))
        .expect("bundled desktop icon is a valid PNG")
}

pub fn main_window_options() -> Options {
    Options::new(bootstrap::load().brand_title())
        .size(1400, 900)
        .min_size(1100, 680)
        .icon(app_icon())
}

fn app_icon_with_badge(has_unread: bool) -> Bitmap {
    let base = app_icon();
    if !has_unread {
        return base;
    }
    let (w, h) = base.size();
    let mut rgba = base.rgba().to_vec();
    let cx = w as f32 * 0.78;
    let cy = h as f32 * 0.22;
    let r = w as f32 * 0.155;
    for y in 0..h {
        for x in 0..w {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r + 2.5 {
                continue;
            }
            let at = ((y * w + x) * 4) as usize;
            let (pr, pg, pb, pa) = (rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]);
            let ring = (r + 2.5 - dist).clamp(0.0, 1.0);
            let dot = (r - dist).clamp(0.0, 1.0);
            let mut out = [pr as f32, pg as f32, pb as f32, pa as f32];
            // White ring then red dot.
            let white = [255.0, 255.0, 255.0];
            for (i, channel) in white.iter().enumerate() {
                out[i] = out[i] * (1.0 - ring) + channel * ring;
            }
            let red = [228.0, 72.0, 77.0];
            for (i, channel) in red.iter().enumerate() {
                out[i] = out[i] * (1.0 - dot) + channel * dot;
            }
            out[3] = out[3].max(ring * 255.0);
            rgba[at] = out[0].round().clamp(0.0, 255.0) as u8;
            rgba[at + 1] = out[1].round().clamp(0.0, 255.0) as u8;
            rgba[at + 2] = out[2].round().clamp(0.0, 255.0) as u8;
            rgba[at + 3] = out[3].round().clamp(0.0, 255.0) as u8;
        }
    }
    Bitmap::from_rgba(w, h, rgba).unwrap_or(base)
}

fn tray_menu(lang: Lang, unread: u32) -> TrayMenu {
    let mut menu = TrayMenu::new();
    if unread > 0 {
        let label = match lang {
            Lang::Zh => format!("{unread} 条未读消息"),
            Lang::En => format!("{unread} unread"),
        };
        menu = menu.item(TrayItem::new("unread", label).disabled(true));
    }
    let brand = bootstrap::load().brand_title();
    menu.item(TrayItem::new("open", format!("{brand}")))
        .item(TrayItem::new(
            "sync",
            match lang {
                Lang::Zh => "立即同步",
                Lang::En => "Sync now",
            },
        ))
        .separator()
        .item(TrayItem::new(
            "quit",
            match lang {
                Lang::Zh => "退出",
                Lang::En => "Quit",
            },
        ))
}

impl DesktopApp {
    fn show_main_window(&mut self, app: &mut AppControl<'_>) {
        if app.windows().contains(&Window::MAIN) {
            app.focus_window(Window::MAIN);
        } else {
            app.open_window(Window::MAIN, main_window_options());
        }
    }
}

impl App for DesktopApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if !app.windows().is_empty() {
            self.window_seen = true;
        }
        if let Some(instance) = &self.instance {
            instance.wake_with(app.waker());
            let schemes = bootstrap::load().url_schemes();
            let activations: Vec<_> = instance.activations().collect();
            let mut focus_token: Option<String> = None;
            let mut any_activation = false;
            for activation in activations {
                any_activation = true;
                if focus_token.is_none() {
                    focus_token = activation.activation_token().map(str::to_string);
                }
                for url in urlhandler::urls_from_args(activation.args().iter().cloned(), &schemes) {
                    if self.ui.pending_urls.len() < 64 {
                        self.ui.pending_urls.push_back(url);
                    }
                }
            }
            if any_activation {
                self.show_main_window(app);
                if let Some(token) = focus_token.as_deref() {
                    app.focus_window_with_token(Window::MAIN, Some(token));
                }
            }
        }
        if !self.tray_tried {
            self.tray_tried = true;
            let icon = app_icon();
            match Tray::new("cn.ruzhila.restsend.desktop", &icon) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    tray.set_icon(&icon);
                    tray.set_tooltip(&bootstrap::load().oem_name().to_string());
                    let unread = self.state.accounts_unread_total();
                    tray.set_menu(&tray_menu(self.state.lang, unread));
                    self.tray = Some(tray);
                    self.tray_sig = Some((unread, self.state.lang));
                }
                Err(error) => {
                    eprintln!("restsend-desktop: system tray unavailable: {error}");
                }
            }
        }
        let unread = self.state.accounts_unread_total();
        let lang = self.state.lang;
        let sig = (unread, lang);
        if self.tray_sig != Some(sig) {
            if let Some(tray) = self.tray.as_ref() {
                tray.set_icon(&app_icon_with_badge(unread > 0));
                let brand = bootstrap::load().brand_title();
                let tooltip = if unread > 0 {
                    match lang {
                        Lang::Zh => format!("{brand} · {unread} 条未读"),
                        Lang::En => format!("{brand} · {unread} unread"),
                    }
                } else {
                    brand
                };
                tray.set_tooltip(&tooltip);
                tray.set_menu(&tray_menu(lang, unread));
            }
            self.tray_sig = Some(sig);
        }
        let events: Vec<TrayEvent> = self
            .tray
            .as_ref()
            .map(|tray| tray.events().collect())
            .unwrap_or_default();
        for event in events {
            match event {
                TrayEvent::Clicked => {
                    if app.is_window_visible(Window::MAIN) {
                        app.hide_window(Window::MAIN);
                    } else {
                        self.show_main_window(app);
                    }
                }
                TrayEvent::Menu(id) if id == "open" => {
                    self.show_main_window(app);
                }
                TrayEvent::Menu(id) if id == "sync" => {
                    if let Some(service) = &self.service {
                        let accounts: Vec<String> = self
                            .state
                            .accounts
                            .iter()
                            .filter(|account| account.real.is_some())
                            .map(|account| account.id.clone())
                            .collect();
                        for account_id in accounts {
                            service.sync_now(&account_id);
                        }
                    }
                    self.pending_toasts
                        .push((t(lang, "syncing").to_string(), IconName::Cloud));
                    if !app.is_window_visible(Window::MAIN) {
                        self.show_main_window(app);
                    }
                }
                TrayEvent::Menu(id) if id == "quit" => {
                    self.persist();
                    app.quit();
                    return;
                }
                _ => {}
            }
        }
        if app.windows().is_empty() && self.window_seen && self.tray.is_none() {
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.sync_visuals(ui);
        // Notifications belong at the top of the window, away from the composer.
        ui.set_toast_position(ToastPosition::TopCenter);
        let typing_now = Instant::now();
        self.ui.typing.retain(|_, peer| peer.until > typing_now);
        if self
            .ui
            .pending_direct
            .as_ref()
            .is_some_and(|pending| pending.created.elapsed() > Duration::from_secs(30))
        {
            self.ui.pending_direct = None;
        }
        let dropped_files: Vec<PathBuf> = ui.dropped_files().to_vec();
        let waker = ui.waker();
        self.ensure_backend(waker);
        self.maybe_auto_update_check();
        self.poll_backend();
        self.process_pending_urls(ui);
        self.execute_pending_chat_action(ui);
        self.maybe_auto_sso(ui);
        self.flush_toasts(ui);
        for path in std::mem::take(&mut self.pending_open_files) {
            open_path_external(ui, &path);
        }
        self.finish_voice();

        if ui.key_pressed(Key::Escape) {
            if self.ui.confirm.is_some() {
                self.ui.confirm = None;
            } else if self.ui.account_switcher_open {
                self.ui.account_switcher_open = false;
            } else if self.ui.settings_tag_edit.is_some() {
                self.ui.settings_tag_edit = None;
                self.ui.settings_tag_input.clear();
            } else if self.ui.remark_editing || self.ui.tag_editing {
                self.ui.remark_editing = false;
                self.ui.tag_editing = false;
            } else if self.ui.join_open && !self.ui.join_busy {
                self.ui.join_open = false;
                self.ui.join_error = None;
            } else if self.ui.contacts_open && !self.ui.contact_busy {
                self.ui.contacts_open = false;
                self.ui.contact_error = None;
            } else if self.ui.login_open && !self.ui.login_busy {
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

        if !self.ui.login_open
            && !self.ui.settings_open
            && !self.ui.group_open
            && !self.ui.join_open
            && !self.ui.forward_open
        {
            for path in dropped_files {
                if path.is_file() {
                    self.handle_attachment_file(ui, path);
                }
            }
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
        let sidebar_w = if w < 1220.0 { 128.0 } else { 172.0 };
        let panel_w = if compact { 252.0 } else { 282.0 };
        let panel_visible = self.state.panel_open;
        let collapsed_w = 46.0;
        let max_list_w =
            (w - rail_w - sidebar_w - 5.0 - if panel_visible { panel_w } else { 0.0 } - 280.0)
                .clamp(230.0, 480.0);
        let min_list_w = 230.0_f32.min(max_list_w);
        if let Some(grab) = self.ui.list_drag {
            if ui.input().down {
                if let Some((px, _)) = ui.pointer() {
                    self.ui.list_width =
                        (px - rail_w - sidebar_w - grab).clamp(min_list_w, max_list_w);
                }
            } else {
                self.ui.list_drag = None;
                self.layout_dirty = true;
            }
        }
        let list_w = self.ui.list_width.clamp(min_list_w, max_list_w);
        let chat_w = if self.ui.list_collapsed {
            (w - rail_w - sidebar_w - collapsed_w - if panel_visible { panel_w } else { 0.0 })
                .max(280.0)
        } else {
            (w - rail_w - sidebar_w - list_w - 5.0 - if panel_visible { panel_w } else { 0.0 })
                .max(280.0)
        };
        let mut set_collapsed: Option<bool> = None;

        ui.row().w(w).h(h).gap(0.0).bg(p.chat_bg).children(|ui| {
            self.account_rail(ui, &p, rail_w);
            self.filter_sidebar(ui, &p, sidebar_w);
            if self.ui.list_collapsed {
                if self.collapsed_list_rail(ui, &p, collapsed_w) {
                    set_collapsed = Some(false);
                }
            } else {
                if self.chat_list_pane(ui, &p, list_w, compact) {
                    set_collapsed = Some(true);
                }
                let (_, divider) = ui
                    .container(
                        Style::row()
                            .w(5.0)
                            .h_fill()
                            .bg(p.surface)
                            .items_center()
                            .justify_center(),
                    )
                    .children_with_response(|ui| {
                        ui.container(Style::row().w(1.0).h_fill().bg(p.line));
                    });
                if divider.hovered() || divider.pressed() {
                    ui.set_cursor(CursorIcon::ResizeHorizontal);
                }
                if divider.pressed() && self.ui.list_drag.is_none() {
                    if let Some((px, _)) = ui.pointer() {
                        self.ui.list_drag = Some(px - (rail_w + sidebar_w + list_w));
                    }
                }
                if divider.released() {
                    self.ui.list_drag = None;
                    self.layout_dirty = true;
                }
            }
            self.chat_pane(ui, &p, chat_w, compact);
            if panel_visible {
                self.context_panel(ui, &p, panel_w, compact);
            }
        });

        if let Some(collapsed) = set_collapsed {
            self.ui.list_collapsed = collapsed;
            self.layout_dirty = false;
            self.persist();
        }
        if self.layout_dirty && !ui.input().down {
            self.layout_dirty = false;
            self.persist();
        }

        if self.ui.settings_open {
            self.settings_modal(ui, &p);
        }
        if self.ui.contacts_open {
            self.contact_modal(ui, &p);
        }
        if self.ui.login_open {
            self.login_modal(ui, &p);
        }
        if self.ui.group_open {
            self.group_modal(ui, &p);
        }
        if self.ui.join_open {
            self.join_group_modal(ui, &p);
        }
        if self.ui.forward_open {
            self.forward_modal(ui, &p);
        }
        if self.ui.confirm.is_some() {
            self.confirm_modal(ui, &p);
        }

        if self.ui.voice.playing.is_some() || self.recorder.is_some() {
            ui.request_repaint_after(Duration::from_millis(60));
        } else if !self.ui.typing.is_empty() {
            ui.request_repaint_after(Duration::from_millis(500));
        }
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Account rail
// ──────────────────────────────────────────────────────────────────────────

impl DesktopApp {
    fn switch_account_ui(&mut self, index: usize) {
        if self.state.switch_account(index) {
            self.scroll_to_end = true;
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.remark_editing = false;
            self.ui.tag_editing = false;
            self.ui.account_switcher_open = false;
            self.ui.notice_expanded.clear();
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
            self.scroll_to_end = true;
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.remark_editing = false;
            self.ui.tag_editing = false;
            self.ui.account_switcher_open = false;
            self.ui.notice_expanded.clear();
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
        }
    }

    fn filter_sidebar(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) {
        let lang = self.state.lang;
        let accounts = self.state.accounts.clone();
        let active_idx = self.state.active_account;
        let Some(active_account) = accounts.get(active_idx) else {
            return;
        };
        let total = active_account.chats.len();
        let direct_count = active_account
            .chats
            .iter()
            .filter(|chat| chat.kind == ChatKind::Direct)
            .count() as u32;
        let group_count = active_account
            .chats
            .iter()
            .filter(|chat| chat.kind == ChatKind::Group)
            .count() as u32;
        let agent_count = active_account
            .chats
            .iter()
            .filter(|chat| chat.kind == ChatKind::Agent)
            .count() as u32;
        let filter = self.state.filter;
        let kind_filter = self.state.kind_filter;
        let tag_filter = self.state.tag_filter.clone();
        let tag_summaries = self.state.tag_summaries();
        let switcher_open = self.ui.account_switcher_open;
        let mut tag_search = self.ui.tag_search.clone();
        let mut switch_to: Option<usize> = None;
        let mut toggle_switcher = false;
        let mut open_settings = false;
        let mut clear_all = false;
        let mut set_kind: Option<Option<ChatKind>> = None;
        let mut set_tag: Option<Option<String>> = None;

        ui.column()
            .w(width)
            .h_fill()
            .bg(p.surface)
            .gap(0.0)
            .children(|ui| {
                // Workspace/account switcher, like Chatwoot's workspace header.
                ui.column().w_fill().px(8.0).pt(12.0).children(|ui| {
                    let active = &accounts[active_idx];
                    let (_, selector_resp) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .h(46.0)
                                .px(8.0)
                                .gap(8.0)
                                .items_center()
                                .rounded(11.0)
                                .bg(p.surface2),
                        )
                        .children_with_response(|ui| {
                            let avatar = Avatar::Initials {
                                initials: active.initials.clone(),
                                hue: active.hue,
                            };
                            draw_avatar(ui, &avatar, 28.0, p.surface2, p);
                            ui.column().w_fill().gap(0.0).children(|ui| {
                                ui.text(active.name.get(lang))
                                    .text_size(12.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                ui.text(active.kind.get(lang))
                                    .text_size(9.5)
                                    .text_color(p.muted)
                                    .truncate();
                            });
                            ui.icon(if switcher_open {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .size(14.0)
                            .text_color(p.muted);
                        });
                    if selector_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if selector_resp.clicked() {
                        toggle_switcher = true;
                    }
                    if switcher_open {
                        ui.column().w_fill().gap(2.0).pt(4.0).children(|ui| {
                            for (idx, account) in accounts.iter().enumerate() {
                                let is_active = idx == active_idx;
                                let (_, row) = ui
                                    .container(
                                        Style::row()
                                            .w_fill()
                                            .h(34.0)
                                            .px(6.0)
                                            .gap(7.0)
                                            .items_center()
                                            .rounded(8.0)
                                            .bg(if is_active { p.accent_soft } else { p.surface }),
                                    )
                                    .children_with_response(|ui| {
                                        let avatar = Avatar::Initials {
                                            initials: account.initials.clone(),
                                            hue: account.hue,
                                        };
                                        draw_avatar(
                                            ui,
                                            &avatar,
                                            22.0,
                                            if is_active { p.accent_soft } else { p.surface },
                                            p,
                                        );
                                        ui.text(account.name.get(lang))
                                            .text_size(11.0)
                                            .font_weight(if is_active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if is_active {
                                                p.accent_strong
                                            } else {
                                                p.ink2
                                            })
                                            .w_fill()
                                            .truncate();
                                        let unread = account.unread_total();
                                        if unread > 0 {
                                            ui.text(unread)
                                                .text_size(9.5)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.accent_strong);
                                        }
                                    });
                                if row.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if row.clicked() && !is_active {
                                    switch_to = Some(idx);
                                }
                            }
                        });
                    }
                });
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));

                ui.scroll().w_fill().h_fill().children(|ui| {
                    ui.column()
                        .w_fill()
                        .px(8.0)
                        .pt(8.0)
                        .pb(10.0)
                        .gap(3.0)
                        .children(|ui| {
                            if sidebar_item(
                                ui,
                                IconName::MessageSquare,
                                t(lang, "all_conversations"),
                                total as u32,
                                filter == Filter::All
                                    && kind_filter.is_none()
                                    && tag_filter.is_none(),
                                p,
                            ) {
                                clear_all = true;
                            }
                            for (kind, key, icon, count) in [
                                (
                                    ChatKind::Direct,
                                    "filter_direct",
                                    IconName::User,
                                    direct_count,
                                ),
                                (
                                    ChatKind::Group,
                                    "filter_group",
                                    IconName::Users,
                                    group_count,
                                ),
                                (
                                    ChatKind::Agent,
                                    "filter_agent",
                                    IconName::Sparkle,
                                    agent_count,
                                ),
                            ] {
                                if kind == ChatKind::Agent && count == 0 {
                                    continue;
                                }
                                let active = kind_filter == Some(kind);
                                if sidebar_item(ui, icon, t(lang, key), count, active, p) {
                                    set_kind = Some(if active { None } else { Some(kind) });
                                }
                            }

                            ui.row()
                                .w_fill()
                                .px(6.0)
                                .pt(10.0)
                                .pb(3.0)
                                .items_center()
                                .children(|ui| {
                                    ui.text(t(lang, "tags_section"))
                                        .text_size(9.5)
                                        .font_weight(FontWeight::BOLD)
                                        .letter_spacing(0.6)
                                        .text_color(p.muted);
                                });
                            if tag_summaries.is_empty() {
                                ui.text(t(lang, "no_tags_hint"))
                                    .text_size(9.5)
                                    .text_color(p.faint);
                            } else {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h(28.0)
                                        .px(6.0)
                                        .gap(5.0)
                                        .items_center()
                                        .bg(p.surface2)
                                        .rounded(7.0),
                                )
                                .children(|ui| {
                                    ui.icon(IconName::Search).size(11.0).text_color(p.muted);
                                    ui.text_input(&mut tag_search)
                                        .placeholder(t(lang, "search_tags"))
                                        .small()
                                        .unframed()
                                        .w_fill();
                                });
                                let needle = tag_search.trim().to_lowercase();
                                let mut matched = 0;
                                for (tag, unread) in &tag_summaries {
                                    let label = tag.get(lang);
                                    if !needle.is_empty() && !label.to_lowercase().contains(&needle)
                                    {
                                        continue;
                                    }
                                    matched += 1;
                                    let active = tag_filter.as_deref() == Some(tag.zh.as_str());
                                    let (_, dot, _) = tag_badge_colors(&tag.zh, p);
                                    let (_, row) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .h(30.0)
                                                .px(8.0)
                                                .gap(7.0)
                                                .items_center()
                                                .rounded(8.0)
                                                .bg(if active { p.accent_soft } else { p.surface }),
                                        )
                                        .children_with_response(|ui| {
                                            ui.container(
                                                Style::row().size(6.0, 6.0).rounded(3.0).bg(dot),
                                            );
                                            ui.text(label)
                                                .text_size(11.5)
                                                .font_weight(if active {
                                                    FontWeight::SEMIBOLD
                                                } else {
                                                    FontWeight::MEDIUM
                                                })
                                                .text_color(if active {
                                                    p.accent_strong
                                                } else {
                                                    p.ink2
                                                })
                                                .w_fill()
                                                .truncate();
                                            if *unread > 0 {
                                                ui.text(*unread)
                                                    .text_size(10.0)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(if active {
                                                        p.accent_strong
                                                    } else {
                                                        p.muted
                                                    });
                                            }
                                        });
                                    if row.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if row.clicked() {
                                        set_tag =
                                            Some(if active { None } else { Some(tag.zh.clone()) });
                                    }
                                }
                                if matched == 0 {
                                    ui.text(t(lang, "no_tags_found"))
                                        .text_size(9.5)
                                        .text_color(p.faint);
                                }
                            }
                        });
                });

                // Bottom profile card, like Chatwoot's current-user footer.
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                let (_, profile_resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .px(10.0)
                            .py(10.0)
                            .gap(8.0)
                            .items_center(),
                    )
                    .children_with_response(|ui| {
                        let avatar = Avatar::Initials {
                            initials: active_account.initials.clone(),
                            hue: active_account.hue,
                        };
                        draw_avatar(ui, &avatar, 30.0, p.surface, p);
                        ui.column().w_fill().gap(0.0).children(|ui| {
                            ui.text(active_account.name.get(lang))
                                .text_size(11.5)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .truncate();
                            let sub = active_account
                                .real
                                .as_ref()
                                .map(|r| r.user_id.clone())
                                .unwrap_or_else(|| t(lang, "demo_account").to_string());
                            ui.text(sub).text_size(9.5).text_color(p.muted).truncate();
                        });
                        ui.icon(IconName::Settings).size(14.0).text_color(p.muted);
                    });
                if profile_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if profile_resp.clicked() {
                    open_settings = true;
                }
            });

        self.ui.tag_search = tag_search;
        if toggle_switcher {
            self.ui.account_switcher_open = !self.ui.account_switcher_open;
        }
        if let Some(idx) = switch_to {
            self.ui.account_switcher_open = false;
            self.switch_account_ui(idx);
        }
        if clear_all {
            self.state.set_filter(Filter::All);
            self.state.set_kind_filter(None);
            self.state.set_tag_filter(None);
        }
        if let Some(kind) = set_kind {
            self.state.set_kind_filter(kind);
            self.state.set_tag_filter(None);
        }
        if let Some(tag) = set_tag {
            self.state.set_tag_filter(tag);
            self.state.set_kind_filter(None);
        }
        if open_settings {
            self.ui.settings_open = true;
        }
    }
}

fn tag_badge_colors(label: &str, p: &Palette) -> (Color, Color, Color) {
    let seed = label.bytes().fold(0u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    let idx = (seed % 5) as usize;
    if p.is_dark {
        match idx {
            0 => (
                Color::hex(0x17342c),
                Color::hex(0x76ccb2),
                Color::hex(0x4fb497),
            ),
            1 => (
                Color::hex(0x2c2415),
                Color::hex(0xe7bd76),
                Color::hex(0xe2b15a),
            ),
            2 => (
                Color::hex(0x211d36),
                Color::hex(0xbcaff7),
                Color::hex(0xa696f0),
            ),
            3 => (
                Color::hex(0x1c2a3a),
                Color::hex(0x9fc2ef),
                Color::hex(0x6ea4df),
            ),
            _ => (
                Color::hex(0x2d2327),
                Color::hex(0xf0a6b8),
                Color::hex(0xdf7d96),
            ),
        }
    } else {
        match idx {
            0 => (
                Color::hex(0xe2f0ea),
                Color::hex(0x135b49),
                Color::hex(0x1d7a63),
            ),
            1 => (
                Color::hex(0xfbf3e2),
                Color::hex(0x85550f),
                Color::hex(0xa86e16),
            ),
            2 => (
                Color::hex(0xf0edfb),
                Color::hex(0x5644ae),
                Color::hex(0x6756c4),
            ),
            3 => (
                Color::hex(0xe8f1fc),
                Color::hex(0x2e5d9c),
                Color::hex(0x4b82c4),
            ),
            _ => (
                Color::hex(0xfbeaf0),
                Color::hex(0xa64766),
                Color::hex(0xd06b8a),
            ),
        }
    }
}

fn tag_pill(ui: &mut Ui<'_>, label: &str, p: &Palette) {
    let (bg, fg, dot) = tag_badge_colors(label, p);
    ui.container(
        Style::row()
            .h(20.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .bg(bg)
            .rounded(6.0),
    )
    .children(|ui| {
        ui.container(Style::row().size(5.0, 5.0).rounded(2.5).bg(dot));
        ui.text(label)
            .text_size(9.5)
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg);
    });
}

fn sidebar_item(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    count: u32,
    active: bool,
    p: &Palette,
) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(32.0)
                .px(8.0)
                .gap(7.0)
                .items_center()
                .rounded(8.0)
                .bg(if active { p.accent_soft } else { p.surface }),
        )
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(14.0)
                .text_color(if active { p.accent_strong } else { p.muted });
            ui.text(label)
                .text_size(11.5)
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { p.accent_strong } else { p.ink2 })
                .w_fill()
                .truncate();
            if count > 0 {
                ui.text(count)
                    .text_size(10.0)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { p.accent_strong } else { p.muted })
                    .tabular_nums(true);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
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
    fn chat_list_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) -> bool {
        let lang = self.state.lang;
        let active_account_id = self.state.active_account().id.clone();
        let typing_snapshot = self.ui.typing.clone();
        let state = &mut self.state;
        let search = &mut self.ui.search;
        let mut select_chat: Option<String> = None;
        let mut filter_clicked: Option<Filter> = None;
        let mut clear_filters = false;
        let mut clear_search = false;
        let mut new_group_clicked = false;
        let mut find_group_clicked = false;
        let mut collapse_requested = false;
        let mut chat_menu_action: Option<(String, ChatMenuAction)> = None;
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
                    .px(18.0)
                    .pt(15.0)
                    .pb(0.0)
                    .gap(0.0)
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_between()
                            .gap(8.0)
                            .children(|ui| {
                                ui.row().items_center().gap(7.0).children(|ui| {
                                    ui.text(t(lang, "messages"))
                                        .text_size(22.0)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.ink);
                                    let count = state.active_account().chats.len();
                                    ui.container(
                                        Style::row()
                                            .h(20.0)
                                            .px(7.0)
                                            .items_center()
                                            .bg(p.surface2)
                                            .rounded(99.0),
                                    )
                                    .children(|ui| {
                                        ui.text(count)
                                            .text_size(10.0)
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.muted)
                                            .tabular_nums(true);
                                    });
                                });
                                ui.row().gap(2.0).items_center().children(|ui| {
                                    if icon_tip_button(
                                        ui,
                                        IconName::Edit,
                                        t(lang, "new_chat_tip"),
                                        p,
                                    ) {
                                        new_group_clicked = true;
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::Users,
                                        t(lang, "find_group_tip"),
                                        p,
                                    ) {
                                        find_group_clicked = true;
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::ChevronLeft,
                                        t(lang, "collapse_list"),
                                        p,
                                    ) {
                                        collapse_requested = true;
                                    }
                                });
                            });
                    });

                // Search box
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(38.0)
                        .mx(14.0)
                        .mt(12.0)
                        .mb(8.0)
                        .px(10.0)
                        .gap(7.0)
                        .items_center()
                        .bg(p.surface2)
                        .border(1.0, p.line)
                        .rounded(10.0),
                )
                .children(|ui| {
                    ui.icon(IconName::Search).size(15.0).text_color(p.muted);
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
                    if !search.is_empty() {
                        let (_, clear_resp) = ui
                            .container(
                                Style::row()
                                    .size(22.0, 22.0)
                                    .items_center()
                                    .justify_center()
                                    .rounded(6.0),
                            )
                            .children_with_response(|ui| {
                                ui.icon(IconName::Close).size(12.0).text_color(p.muted);
                            });
                        if clear_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if clear_resp.clicked() {
                            clear_search = true;
                        }
                    }
                });
                state.search = search.clone();

                // Chatwoot-style status tabs with counts and underline.
                let total = state.active_account().chats.len() as u32;
                let unread = state.active_account().unread_total();
                let needs = state.active_account().pending_total();
                ui.row().w_fill().gap(18.0).px(18.0).pt(2.0).children(|ui| {
                    for (filter, key, count) in [
                        (Filter::All, "filter_all", total),
                        (Filter::Unread, "filter_unread", unread),
                        (Filter::Needs, "filter_needs", needs),
                    ] {
                        let active = state.filter == filter;
                        let (_, resp) = ui
                            .container(Style::column().gap(4.0).pt(2.0).items_center())
                            .children_with_response(|ui| {
                                ui.row().items_center().gap(4.0).children(|ui| {
                                    ui.text(t(lang, key))
                                        .text_size(12.0)
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if active { p.accent_strong } else { p.muted });
                                    ui.text(count)
                                        .text_size(10.0)
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if active { p.accent_strong } else { p.muted })
                                        .tabular_nums(true);
                                });
                                ui.container(Style::row().w_fill().h(2.0).rounded(1.0).bg(
                                    if active {
                                        p.accent
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    },
                                ));
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            filter_clicked = Some(filter);
                        }
                    }
                });
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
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
                        .estimated_row_height(66.0)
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
                            let tag = chat.tag.as_ref().map(|tag| tag.get(lang).to_string());
                            let mut more_clicked = false;
                            ui.container(Style::row().w_fill().px(8.0).py(2.0))
                                .children(|ui| {
                                    let row_bg = if active { p.accent_soft } else { p.surface };
                                    let (_, resp) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .px(10.0)
                                                .py(7.0)
                                                .gap(10.0)
                                                .items_start()
                                                .bg(row_bg)
                                                .rounded(11.0),
                                        )
                                        .children_with_response(|ui| {
                                            let ring =
                                                if active { p.accent_soft } else { p.surface };
                                            draw_avatar(ui, &chat.avatar, 40.0, ring, p);
                                            ui.column().w_fill().gap(2.0).children(|ui| {
                                                ui.row().w_fill().items_center().gap(5.0).children(
                                                    |ui| {
                                                        let name_color = if chat.muted {
                                                            p.muted
                                                        } else if chat.remark.is_some() {
                                                            p.remark_ink()
                                                        } else {
                                                            p.ink
                                                        };
                                                        ui.text(chat.display_name(lang))
                                                            .text_size(12.5)
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(name_color)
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
                                                            .text_size(10.0)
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
                                                        let typing = hit_preview.is_none()
                                                            && typing_snapshot
                                                                .get(&(
                                                                    active_account_id.clone(),
                                                                    chat.topic_id.clone(),
                                                                ))
                                                                .is_some_and(|peer| {
                                                                    peer.until > Instant::now()
                                                                });
                                                        let preview_text = if typing {
                                                            t(lang, "typing_indicator")
                                                        } else {
                                                            hit_preview.as_deref().unwrap_or_else(
                                                                || chat.preview.get(lang),
                                                            )
                                                        };
                                                        ui.text(preview_text)
                                                            .text_size(11.5)
                                                            .text_color(if typing {
                                                                p.accent_strong
                                                            } else {
                                                                p.muted
                                                            })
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
                                                        let (_, more) = ui
                                                            .container(
                                                                Style::row()
                                                                    .size(20.0, 20.0)
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .rounded(6.0),
                                                            )
                                                            .children_with_response(|ui| {
                                                                ui.icon(IconName::More)
                                                                    .size(14.0)
                                                                    .text_color(p.faint);
                                                            });
                                                        if more.hovered() {
                                                            ui.set_cursor(CursorIcon::Pointer);
                                                        }
                                                        ui.tooltip(&more, t(lang, "chat_actions"));
                                                        if more.clicked() {
                                                            more_clicked = true;
                                                        }
                                                        if let Some(Some(action)) = ui
                                                            .dropdown_menu(&more)
                                                            .align(cpui::Align::End)
                                                            .children(|ui| {
                                                                chat_menu_items(ui, lang, chat)
                                                            })
                                                        {
                                                            chat_menu_action =
                                                                Some((chat.id.clone(), action));
                                                        }
                                                    },
                                                );
                                                if tag.is_some() || chat.kind == ChatKind::Group {
                                                    ui.row()
                                                        .w_fill()
                                                        .items_center()
                                                        .gap(6.0)
                                                        .pt(1.0)
                                                        .children(|ui| {
                                                            if let Some(tag) = &tag {
                                                                tag_pill(ui, tag, p);
                                                            }
                                                            ui.container(Style::row().w_fill());
                                                            if chat.kind == ChatKind::Group {
                                                                ui.icon(IconName::Users)
                                                                    .size(11.0)
                                                                    .text_color(p.muted);
                                                                ui.text(chat.members.max(1))
                                                                    .text_size(10.0)
                                                                    .text_color(p.muted)
                                                                    .tabular_nums(true);
                                                            }
                                                        });
                                                }
                                            });
                                        });
                                    if resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if resp.clicked() && !more_clicked {
                                        select_chat = Some(chat.id.clone());
                                    }
                                    if let Some(Some(action)) = ui
                                        .context_menu(&resp)
                                        .children(|ui| chat_menu_items(ui, lang, chat))
                                    {
                                        chat_menu_action = Some((chat.id.clone(), action));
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
        if clear_search {
            self.state.search.clear();
            self.ui.search.clear();
        }
        if clear_filters {
            self.state.filter = Filter::All;
            self.state.kind_filter = None;
            self.state.tag_filter = None;
            self.state.search.clear();
            self.ui.search.clear();
            self.ui.tag_search.clear();
            self.state.set_filter(Filter::All);
        }
        if chat_menu_action.is_some() {
            select_chat = None;
        }
        if let Some(chat_id) = select_chat {
            self.select_chat_ui(&chat_id);
        }
        if let Some((chat_id, action)) = chat_menu_action {
            match action {
                ChatMenuAction::TogglePin => {
                    self.apply_chat_pref(ui, lang, PrefAction::TogglePin(chat_id));
                }
                ChatMenuAction::ToggleMute => {
                    self.apply_chat_pref(ui, lang, PrefAction::ToggleMute(chat_id));
                }
                ChatMenuAction::ClearMessages | ChatMenuAction::DeleteConversation => {
                    let account_id = self.state.active_account().id.clone();
                    if let Some(chat) = self.state.active_account().chat(&chat_id) {
                        let topic_id = chat.topic_id.clone();
                        let action = if action == ChatMenuAction::ClearMessages {
                            ConfirmAction::ClearMessages {
                                account_id,
                                topic_id,
                                chat_id,
                            }
                        } else {
                            ConfirmAction::DeleteConversation {
                                account_id,
                                topic_id,
                                chat_id,
                            }
                        };
                        self.ui.confirm = Some(action);
                    }
                }
            }
        }
        if find_group_clicked {
            if self.state.active_account().real.is_some() {
                self.ui.join_open = true;
                self.ui.join_busy = false;
                self.ui.join_lookup = None;
                self.ui.join_error = None;
            } else {
                ui.toast(t(lang, "group_real_only"));
            }
        }
        if new_group_clicked {
            if self.state.active_account().real.is_some() {
                self.ui.group_open = true;
                self.ui.group_error = None;
            } else {
                ui.toast(t(lang, "group_real_only"));
            }
        }
        let _ = compact;
        collapse_requested
    }

    fn collapsed_list_rail(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) -> bool {
        let lang = self.state.lang;
        let unread = self.state.active_account().unread_total();
        let mut expand = false;
        ui.column()
            .w(width)
            .h_fill()
            .bg(p.surface)
            .items_center()
            .pt(14.0)
            .gap(10.0)
            .children(|ui| {
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .size(32.0, 32.0)
                            .items_center()
                            .justify_center()
                            .bg(p.surface2)
                            .border(1.0, p.line)
                            .rounded(9.0),
                    )
                    .children_with_response(|ui| {
                        ui.icon(IconName::ChevronRight)
                            .size(16.0)
                            .text_color(p.ink2);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                ui.tooltip(&resp, t(lang, "expand_list"));
                if resp.clicked() {
                    expand = true;
                }
                if unread > 0 {
                    ui.container(
                        Style::row()
                            .h(18.0)
                            .min_w(18.0)
                            .px(5.0)
                            .items_center()
                            .justify_center()
                            .bg(p.accent)
                            .rounded(99.0),
                    )
                    .children(|ui| {
                        ui.text(unread.min(99))
                            .text_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.on_accent)
                            .tabular_nums(true);
                    });
                }
            });
        expand
    }
}

fn chat_menu_items(ui: &mut Ui<'_>, lang: Lang, chat: &Chat) -> Option<ChatMenuAction> {
    let mut action = None;
    if ui
        .menu_item(if chat.pinned {
            t(lang, "unpin_chat")
        } else {
            t(lang, "pin_chat")
        })
        .icon(IconName::Pin)
        .clicked()
    {
        action = Some(ChatMenuAction::TogglePin);
    }
    if ui
        .menu_item(if chat.muted {
            t(lang, "unmute_chat")
        } else {
            t(lang, "mute_chat")
        })
        .icon(if chat.muted {
            IconName::Bell
        } else {
            IconName::BellOff
        })
        .clicked()
    {
        action = Some(ChatMenuAction::ToggleMute);
    }
    ui.menu_separator();
    if ui
        .menu_item(t(lang, "clear_messages"))
        .icon(IconName::Eraser)
        .clicked()
    {
        action = Some(ChatMenuAction::ClearMessages);
    }
    if ui
        .menu_item(t(lang, "delete_chat"))
        .icon(IconName::Trash)
        .danger()
        .clicked()
    {
        action = Some(ChatMenuAction::DeleteConversation);
    }
    action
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
    fn chat_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) {
        let lang = self.state.lang;
        self.request_missing_media();
        if let Some(path) = ui
            .file_dialog_result("attach-file")
            .and_then(|paths| paths.first().cloned())
        {
            self.handle_attachment_file(ui, path);
        }
        let bg_view = self.ui.chat_bg_view;
        let bg_bitmap = self.prepare_chat_bg(
            bg_view.0.round().max(1.0) as u32,
            bg_view.1.round().max(1.0) as u32,
        );
        let is_demo = self.state.active_account().demo;
        let active_account_id = self.state.active_account().id.clone();
        let active_status = self.state.active_account().status.clone();
        let bot_action_pending = self.ui.bot_action_pending.clone();
        let bot_action_errors = self.ui.bot_action_errors.clone();
        let Some(chat) = self.state.active_chat() else {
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
        let mut typing_requested = false;
        let typing_key = (active_account_id.clone(), chat.topic_id.clone());
        let typing_peer = self
            .ui
            .typing
            .get(&typing_key)
            .filter(|peer| peer.until > Instant::now());
        let typing_text = if let Some(peer) = typing_peer {
            let name = if chat.kind == ChatKind::Direct {
                Some(chat.display_name(lang).to_string())
            } else {
                peer.user_id
                    .as_ref()
                    .and_then(|uid| {
                        self.ui
                            .member_lists
                            .get(&chat.topic_id)
                            .and_then(|members| {
                                members
                                    .iter()
                                    .find(|m| &m.user_id == uid)
                                    .map(|m| m.name.get(lang).to_string())
                            })
                    })
                    .or_else(|| peer.user_id.clone())
            };
            match name {
                Some(name) => format!("{} {}", name, t(lang, "typing_user")),
                None => t(lang, "typing_indicator").to_string(),
            }
        } else {
            String::new()
        };
        let typing_active = !typing_text.is_empty();
        let presence_text = if typing_active {
            typing_text
        } else {
            chat.presence.get(lang).to_string()
        };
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
        let mut attach_clicked = false;
        let mut pasted_image: Option<ClipboardImage> = None;
        let mut mic_clicked = false;
        let mut cancel_recording = false;
        let mut stop_recording = false;
        let recording = self.recorder.is_some();
        let record_secs = self
            .record_started
            .elapsed()
            .as_secs()
            .min(crate::audio::MAX_SECONDS as u64);
        let toast_note: Option<(String, IconName)> = None;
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
        let mut bg_measured: Option<(f32, f32)> = None;
        let chat_topic_id = chat.topic_id.clone();
        let chat_notice = self.ui.notices.get(&chat_topic_id).cloned();
        let notice_expanded = self.ui.notice_expanded.contains(&chat_topic_id);
        let mut toggle_notice = false;
        let mut reconnect_clicked = false;
        let chat_search_open_for_filter = chat_search_open;
        let chat_search_for_filter = chat_search.clone();
        let searching = chat_search_open_for_filter && !chat_search_for_filter.trim().is_empty();
        let filtered_messages: Option<Vec<Message>> = if searching {
            let needle = chat_search_for_filter.trim().to_lowercase();
            Some(
                chat.messages
                    .iter()
                    .filter(|message| match &message.kind {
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
                    })
                    .cloned()
                    .collect(),
            )
        } else {
            None
        };

        ui.column()
            .w(width)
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
                            ui.text(&presence_text)
                                .text_size(11.5)
                                .text_color(if typing_active {
                                    p.accent_strong
                                } else {
                                    p.muted
                                })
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
                    });
                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                if !matches!(active_status, AccountStatus::Online) {
                    let (message, bg, fg) = match &active_status {
                        AccountStatus::Offline => (
                            t(lang, "network_offline").to_string(),
                            p.amber_soft,
                            p.amber_ink,
                        ),
                        AccountStatus::Connecting => (
                            t(lang, "network_connecting").to_string(),
                            p.accent_soft,
                            p.accent_strong,
                        ),
                        AccountStatus::NeedsReauth => (
                            t(lang, "network_reauth").to_string(),
                            p.amber_soft,
                            p.amber_ink,
                        ),
                        AccountStatus::Error(reason) => (
                            format!("{} · {reason}", t(lang, "network_offline")),
                            p.amber_soft,
                            p.amber_ink,
                        ),
                        AccountStatus::Online => unreachable!(),
                    };
                    ui.row()
                        .w_fill()
                        .px(16.0)
                        .py(6.0)
                        .gap(8.0)
                        .items_center()
                        .bg(bg)
                        .children(|ui| {
                            ui.icon(IconName::Alert).size(14.0).text_color(fg);
                            ui.text(message)
                                .text_size(11.5)
                                .text_color(fg)
                                .w_fill()
                                .truncate();
                            if ui
                                .button(t(lang, "reconnect_now"))
                                .outline()
                                .small()
                                .clicked()
                            {
                                reconnect_clicked = true;
                            }
                        });
                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                }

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

                // Messages: keep a borrowed view unless an in-chat search is active.
                let messages: &[Message] = filtered_messages.as_deref().unwrap_or(&chat.messages);
                let images = &self.ui.loaded_images;
                let scroll_requested = self.scroll_to_end;
                if let Some(notice) = chat_notice.as_ref() {
                    let (_, notice_resp) = ui
                        .container(
                            Style::column()
                                .w_fill()
                                .mx(12.0)
                                .mt(8.0)
                                .bg(p.surface)
                                .border(1.0, p.line)
                                .rounded(12.0)
                                .shadow(18.0, 4.0, p.shadow),
                        )
                        .children_with_response(|ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .min_h(36.0)
                                    .px(12.0)
                                    .py(6.0)
                                    .gap(8.0)
                                    .items_center(),
                            )
                            .children(|ui| {
                                ui.icon(IconName::Bell)
                                    .size(14.0)
                                    .text_color(p.accent_strong);
                                ui.text(t(lang, "group_notice"))
                                    .text_size(11.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_strong);
                                if notice_expanded {
                                    if !notice.publisher.trim().is_empty() {
                                        ui.text(format!(
                                            "{} {} · {}",
                                            t(lang, "group_notice_by"),
                                            notice.publisher,
                                            notice.updated_at
                                        ))
                                        .text_size(10.0)
                                        .text_color(p.muted)
                                        .truncate();
                                    }
                                } else {
                                    let summary =
                                        notice.text.lines().next().unwrap_or("").trim().to_string();
                                    ui.text(summary)
                                        .text_size(11.5)
                                        .text_color(p.ink2)
                                        .w_fill()
                                        .truncate();
                                }
                                ui.icon(if notice_expanded {
                                    IconName::ChevronUp
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(14.0)
                                .text_color(p.muted);
                            });
                            if notice_expanded {
                                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                ui.container(Style::column().w_fill().px(12.0).pt(8.0).pb(10.0))
                                    .children(|ui| {
                                        ui.text(&notice.text).text_size(12.5).text_color(p.ink2);
                                    });
                            }
                        });
                    if notice_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if notice_resp.clicked() {
                        toggle_notice = true;
                    }
                }
                let (_, bg_area) = ui.stack().w_fill().h_fill().children_with_response(|ui| {
                    if let Some(bitmap) = bg_bitmap.as_ref() {
                        ui.image(bitmap).w(Sizing::FILL).h(Sizing::FILL);
                        ui.container(
                            Style::column()
                                .w_fill()
                                .h_fill()
                                .bg(p.chat_bg.alpha(if p.is_dark { 0.28 } else { 0.16 })),
                        );
                    }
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
                            .stick_to_end()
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
                                    &bot_action_pending,
                                    &bot_action_errors,
                                    is_demo,
                                    selecting,
                                    selected_ids.iter().any(|id| id == &messages[row].id),
                                    &mut toggle_select,
                                    &mut actions,
                                );
                            });
                        if scroll_requested && !messages.is_empty() {
                            ui.scroll_to_end(&list_response);
                        }
                    }
                });
                let rect = bg_area.rect();
                if rect.w > 1.0 && rect.h > 1.0 {
                    bg_measured = Some((rect.w, rect.h));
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
                                    let input = ui
                                        .text_input(&mut draft)
                                        .placeholder(placeholder)
                                        .unframed()
                                        .w_fill()
                                        .response();
                                    if input.pasted() {
                                        if let Some(image) = ui.clipboard_image() {
                                            pasted_image = Some(image);
                                        }
                                    }
                                    if input.changed() && !draft.trim().is_empty() {
                                        typing_requested = true;
                                    }
                                    if input.submitted() && has_text {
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

        if let Some((w, h)) = bg_measured {
            if (self.ui.chat_bg_view.0 - w).abs() > 1.0 || (self.ui.chat_bg_view.1 - h).abs() > 1.0
            {
                self.ui.chat_bg_view = (w, h);
                ui.request_repaint();
            }
        }
        if reconnect_clicked {
            if let Some(service) = &self.service {
                service.reconnect(&active_account_id);
            }
            self.toast_later(t(lang, "reconnecting"), IconName::Cloud);
        }
        if toggle_notice {
            if self.ui.notice_expanded.contains(&chat_topic_id) {
                self.ui.notice_expanded.remove(&chat_topic_id);
            } else {
                self.ui.notice_expanded.insert(chat_topic_id.clone());
            }
        }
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
        if let Some(image) = pasted_image {
            if let Some(path) = write_clipboard_image(&image) {
                self.handle_image_file(ui, path);
            }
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
        if clear_reply {
            self.state.clear_reply();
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
        if typing_requested && self.state.active_account().real.is_some() {
            let key = (active_account_id.clone(), chat_topic_id.clone());
            let now = Instant::now();
            let due = self.ui.typing_sent.get(&key).map_or(true, |last| {
                now.duration_since(*last) >= Duration::from_secs(2)
            });
            if due {
                self.ui.typing_sent.insert(key, now);
                if let Some(service) = &self.service {
                    service.typing(&active_account_id, &chat_topic_id);
                }
            }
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
    bot_pending: &HashSet<(String, String)>,
    bot_errors: &HashMap<String, String>,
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
    let wide = matches!(
        message.kind,
        MessageKind::Run(_) | MessageKind::Approval(_) | MessageKind::BotCard(_)
    );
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
                    message_bubble(
                        ui,
                        messages,
                        index,
                        chat,
                        p,
                        lang,
                        voice,
                        images,
                        bot_pending,
                        bot_errors,
                        actions,
                    );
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
                        message_bubble(
                            ui,
                            messages,
                            index,
                            chat,
                            p,
                            lang,
                            voice,
                            images,
                            bot_pending,
                            bot_errors,
                            actions,
                        );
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

fn bot_template_colors(template: BotCardTemplate, p: &Palette) -> (Color, Color, Color) {
    match template {
        BotCardTemplate::Neutral => (p.paper, p.line, p.muted),
        BotCardTemplate::Blue => (p.agent_soft, p.agent_line, p.agent_ink),
        BotCardTemplate::Green => (p.accent_soft, p.accent, p.accent_strong),
        BotCardTemplate::Orange => (p.amber_wash, p.amber_line, p.amber),
        BotCardTemplate::Red => (
            p.danger.alpha(if p.is_dark { 0.16 } else { 0.08 }),
            p.danger.alpha(0.36),
            p.danger,
        ),
        BotCardTemplate::Teal => (p.accent_soft2, p.accent, p.accent_strong),
    }
}

enum MdRun {
    Text(String),
    Bold(String),
    Italic(String),
    Code(String),
    Link(String, String),
}

fn parse_md_inline(input: &str) -> Vec<MdRun> {
    let mut runs = Vec::new();
    let mut rest = input;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                if end > 0 {
                    runs.push(MdRun::Bold(after[..end].to_string()));
                    rest = &after[end + 2..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    runs.push(MdRun::Code(after[..end].to_string()));
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](") {
                let label = &after[..close];
                let tail = &after[close + 2..];
                if let Some(end) = tail.find(')') {
                    let url = tail[..end].trim();
                    if !label.is_empty()
                        && (url.starts_with("https://") || url.starts_with("http://"))
                    {
                        runs.push(MdRun::Link(label.to_string(), url.to_string()));
                        rest = &tail[end + 1..];
                        continue;
                    }
                }
            }
        }
        if let Some(after) = rest.strip_prefix('*') {
            if !after.starts_with('*') {
                if let Some(end) = after.find('*') {
                    if end > 0 {
                        runs.push(MdRun::Italic(after[..end].to_string()));
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        let mut end = rest.len();
        for (idx, ch) in rest.char_indices().skip(1) {
            if matches!(ch, '*' | '`' | '[') {
                end = idx;
                break;
            }
        }
        if end == 0 {
            end = rest
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(rest.len());
        }
        runs.push(MdRun::Text(rest[..end].to_string()));
        rest = &rest[end..];
    }
    runs
}

fn render_md_inline(
    ui: &mut Ui<'_>,
    line: &str,
    p: &Palette,
    size: f32,
    color: Color,
    bold_all: bool,
    actions: &mut Vec<MsgAction>,
) {
    let runs = parse_md_inline(line);
    if runs.is_empty() {
        return;
    }
    let clicked = ui
        .rich_text::<String>(|t| {
            for run in &runs {
                match run {
                    MdRun::Text(text) => {
                        if bold_all {
                            t.text(text).font_weight(FontWeight::BOLD);
                        } else {
                            t.text(text);
                        }
                    }
                    MdRun::Bold(text) => {
                        t.bold(text);
                    }
                    MdRun::Italic(text) => {
                        t.italic(text);
                    }
                    MdRun::Code(text) => {
                        t.code(text);
                    }
                    MdRun::Link(label, url) => {
                        t.link(label, url.clone());
                    }
                }
            }
        })
        .text_size(size)
        .text_color(color)
        .w_fill()
        .clicked_key();
    if let Some(url) = clicked {
        if url.starts_with("https://") || url.starts_with("http://") {
            actions.push(MsgAction::OpenUrl(url));
        }
    }
    let _ = p;
}

/// Lightweight markdown renderer for chat messages and bot cards: headings,
/// bold/italic/inline code/links, fenced code blocks, lists, quotes and rules.
fn markdown_view(
    ui: &mut Ui<'_>,
    markdown: &str,
    p: &Palette,
    _lang: Lang,
    actions: &mut Vec<MsgAction>,
) {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let raw = lines[index];
        let trimmed = raw.trim();
        if let Some(lang_tag) = trimmed.strip_prefix("```") {
            let mut code = Vec::new();
            index += 1;
            while index < lines.len() && !lines[index].trim().starts_with("```") {
                code.push(lines[index]);
                index += 1;
            }
            if index < lines.len() {
                index += 1;
            }
            ui.container(
                Style::column()
                    .w_fill()
                    .p(8.0)
                    .gap(2.0)
                    .bg(p.surface2)
                    .border(1.0, p.line)
                    .rounded(8.0),
            )
            .children(|ui| {
                if !lang_tag.trim().is_empty() {
                    ui.text(lang_tag.trim())
                        .text_size(9.5)
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted);
                }
                ui.text(code.join("\n"))
                    .text_size(11.0)
                    .mono()
                    .text_color(p.ink2)
                    .selectable();
            });
            continue;
        }
        if trimmed.is_empty() {
            index += 1;
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.container(Style::row().w_fill().h(1.0).bg(p.line));
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "))
        {
            let size = if trimmed.starts_with("### ") {
                13.5
            } else if trimmed.starts_with("## ") {
                14.5
            } else {
                16.0
            };
            render_md_inline(ui, rest, p, size, p.ink, true, actions);
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("> ")
            .or_else(|| trimmed.strip_prefix(">"))
        {
            ui.container(
                Style::row()
                    .w_fill()
                    .gap(0.0)
                    .bg(p.quote_bg)
                    .rounded(6.0)
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.container(Style::row().w(3.0).h_fill().bg(p.accent));
                ui.container(Style::column().w_fill().px(8.0).py(4.0))
                    .children(|ui| {
                        render_md_inline(ui, rest.trim(), p, 12.0, p.ink2, false, actions);
                    });
            });
            index += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            ui.row().w_fill().items_start().gap(6.0).children(|ui| {
                ui.text("•")
                    .text_size(13.0)
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.accent_strong);
                ui.column().w_fill().children(|ui| {
                    render_md_inline(ui, rest, p, 12.5, p.ink, false, actions);
                });
            });
            index += 1;
            continue;
        }
        if let Some((number, rest)) = md_numbered_item(trimmed) {
            ui.row().w_fill().items_start().gap(6.0).children(|ui| {
                ui.text(format!("{number}."))
                    .text_size(11.5)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.muted)
                    .tabular_nums(true);
                ui.column().w_fill().children(|ui| {
                    render_md_inline(ui, rest, p, 12.5, p.ink, false, actions);
                });
            });
            index += 1;
            continue;
        }
        render_md_inline(ui, trimmed, p, 12.5, p.ink, false, actions);
        index += 1;
    }
}

fn md_numbered_item(line: &str) -> Option<(String, &str)> {
    let digits_len = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits_len == 0 {
        return None;
    }
    let rest = line.get(digits_len..)?;
    let rest = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))?;
    Some((line[..digits_len].to_string(), rest))
}

fn message_bubble(
    ui: &mut Ui<'_>,
    messages: &[Message],
    index: usize,
    chat: &Chat,
    p: &Palette,
    lang: Lang,
    voice: &VoiceUi,
    images: &HashMap<String, Bitmap>,
    bot_pending: &HashSet<(String, String)>,
    bot_errors: &HashMap<String, String>,
    actions: &mut Vec<MsgAction>,
) {
    let message = &messages[index];
    let _ = index;
    let is_me = message.from == Sender::Me;
    match &message.kind {
        MessageKind::Text { text } => {
            let resolved_quote: Option<(L, L)> = message.quote.as_ref().map(|quote| {
                if let Some(original) = quote
                    .reply_id
                    .as_deref()
                    .and_then(|id| chat.messages.iter().find(|m| m.id == id))
                {
                    let sender = match original.from {
                        Sender::Me => l("我", "Me"),
                        _ => original
                            .sender
                            .clone()
                            .unwrap_or_else(|| quote.sender.clone()),
                    };
                    let preview = original
                        .plain_text(lang)
                        .or_else(|| match &original.kind {
                            MessageKind::Image(_) => {
                                Some(pick(lang, "[图片]", "[Image]").to_string())
                            }
                            MessageKind::Voice(_) => {
                                Some(pick(lang, "[语音]", "[Voice]").to_string())
                            }
                            MessageKind::File(card) => Some(format!(
                                "{} {}",
                                pick(lang, "[文件]", "[File]"),
                                card.name.get(lang)
                            )),
                            MessageKind::Recalled => {
                                Some(pick(lang, "消息已撤回", "Message recalled").to_string())
                            }
                            MessageKind::Run(_) => {
                                Some(pick(lang, "Agent 运行结果", "Agent run result").to_string())
                            }
                            MessageKind::Approval(_) => {
                                Some(pick(lang, "审批请求", "Approval request").to_string())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| quote.text.get(lang).to_string());
                    (sender, L::same(preview))
                } else {
                    (quote.sender.clone(), quote.text.clone())
                }
            });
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
                if let Some((quote_sender, quote_text)) = &resolved_quote {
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
                                ui.text(quote_sender.get(lang))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_strong)
                                    .truncate();
                                ui.text(quote_text.get(lang))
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
                        message_status_ui(ui, message, is_me, p, lang, actions);
                    });
                }
            });
        }
        MessageKind::Markdown { text } => {
            let md = text.get(lang).to_string();
            ui.container(
                bubble_style(is_me, p)
                    .w_fill()
                    .max_w(520.0)
                    .px(12.0)
                    .pt(9.0)
                    .pb(6.0)
                    .gap(4.0),
            )
            .children(|ui| {
                markdown_view(ui, &md, p, lang, actions);
                ui.row().self_end().items_center().gap(4.0).children(|ui| {
                    ui.text(&message.time)
                        .text_size(10.0)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    message_status_ui(ui, message, is_me, p, lang, actions);
                });
            });
        }
        MessageKind::BotCard(card) => {
            let (card_bg, card_border, accent_fg) = bot_template_colors(card.template, p);
            let resolved = card.resolved.clone();
            let fields = card.fields.clone();
            let actions_defs = card.actions.clone();
            let markdown = card.markdown.get(lang).to_string();
            let subtitle = card.subtitle.clone();
            let footer = card.footer.clone();
            let title = card.title.get(lang).to_string();
            let template_tag = match card.template {
                BotCardTemplate::Blue => Some(pick(lang, "通知", "INFO")),
                BotCardTemplate::Green => Some(pick(lang, "成功", "SUCCESS")),
                BotCardTemplate::Orange => Some(pick(lang, "待处理", "ACTION")),
                BotCardTemplate::Red => Some(pick(lang, "高风险", "ALERT")),
                BotCardTemplate::Teal => Some(pick(lang, "自动化", "AUTOMATION")),
                BotCardTemplate::Neutral => None,
            };
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(card_bg)
                    .border(1.0, card_border)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_start().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(accent_fg.alpha(if p.is_dark { 0.18 } else { 0.12 }))
                            .border(1.0, card_border)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Zap).size(17.0).text_color(accent_fg);
                    });
                    ui.column().w_fill().gap(2.0).children(|ui| {
                        ui.row().w_fill().items_center().gap(6.0).children(|ui| {
                            ui.text(t(lang, "bot_agent_label"))
                                .text_size(9.5)
                                .font_weight(FontWeight::BOLD)
                                .letter_spacing(0.8)
                                .text_color(accent_fg);
                            if let Some(tag) = template_tag {
                                ui.text(tag)
                                    .text_size(9.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted);
                            }
                        });
                        if !title.is_empty() {
                            ui.text(&title)
                                .text_size(15.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink)
                                .w_fill()
                                .truncate();
                        }
                        if let Some(subtitle) = &subtitle {
                            ui.text(subtitle.get(lang))
                                .text_size(11.0)
                                .text_color(p.muted)
                                .w_fill()
                                .truncate();
                        }
                    });
                });
                if !markdown.trim().is_empty() {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .p(10.0)
                            .gap(3.0)
                            .bg(p.paper.alpha(if p.is_dark { 0.55 } else { 0.72 }))
                            .border(1.0, p.line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        markdown_view(ui, &markdown, p, lang, actions);
                    });
                }
                if !fields.is_empty() {
                    ui.column().w_fill().gap(5.0).children(|ui| {
                        for field in &fields {
                            ui.row().w_fill().items_start().gap(8.0).children(|ui| {
                                ui.text(field.label.get(lang))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted)
                                    .w(96.0)
                                    .truncate();
                                ui.text(field.value.get(lang))
                                    .text_size(11.5)
                                    .text_color(p.ink)
                                    .w_fill();
                            });
                        }
                    });
                }
                if let Some(resolved) = &resolved {
                    ui.row().w_fill().items_center().gap(6.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .size(22.0, 22.0)
                                .items_center()
                                .justify_center()
                                .bg(accent_fg.alpha(if p.is_dark { 0.20 } else { 0.13 }))
                                .rounded(11.0),
                        )
                        .children(|ui| {
                            ui.icon(IconName::Check).size(12.0).text_color(accent_fg);
                        });
                        ui.text(t(lang, "bot_action_done"))
                            .text_size(11.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent_fg);
                        ui.text(resolved.get(lang))
                            .text_size(11.0)
                            .text_color(p.ink2)
                            .w_fill()
                            .truncate();
                    });
                } else if !actions_defs.is_empty() {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(6.0)
                        .gap_y(6.0)
                        .children(|ui| {
                            for action in &actions_defs {
                                let key = (message.id.clone(), action.id.clone());
                                let pending = bot_pending.contains(&key);
                                let label = if pending {
                                    t(lang, "bot_pending")
                                } else {
                                    action.label.get(lang)
                                };
                                let is_link = action.action_type == "url" && action.url.is_some();
                                let button = ui.button(label);
                                let button = match action.style.as_str() {
                                    "primary" => button.primary(),
                                    "danger" => button.danger(),
                                    _ => button.outline(),
                                };
                                let button = button.small().loading(pending).disabled(pending);
                                let button = if is_link {
                                    button.icon(IconName::ArrowUpRight)
                                } else {
                                    button
                                };
                                if button.clicked() {
                                    actions.push(MsgAction::BotAction {
                                        message_id: message.id.clone(),
                                        action_id: action.id.clone(),
                                        value: action.value.clone(),
                                    });
                                }
                            }
                        });
                    for action in &actions_defs {
                        if let Some(error) =
                            bot_errors.get(&format!("{}:{}", message.id, action.id))
                        {
                            ui.text(format!("{}: {error}", t(lang, "bot_action_failed")))
                                .text_size(10.5)
                                .text_color(p.danger);
                        }
                    }
                }
                if let Some(footer) = &footer {
                    ui.container(Style::row().w_fill().h(1.0).bg(card_border));
                    ui.text(footer.get(lang))
                        .text_size(10.0)
                        .text_color(p.muted);
                }
                ui.row().self_end().items_center().gap(4.0).children(|ui| {
                    ui.text(&message.time)
                        .text_size(10.0)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    message_status_ui(ui, message, is_me, p, lang, actions);
                });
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
            let (inner_w, inner_h) = match images.get(&message.id).map(|b| b.size()) {
                Some((width, height)) => {
                    let w = width.max(1) as f32;
                    let h = height.max(1) as f32;
                    let scale = (336.0 / w).min(240.0 / h).min(2.0);
                    ((w * scale).round().max(48.0), (h * scale).round().max(48.0))
                }
                None if matches!(card.source, ImageSource::DemoLanding) => (336.0, 198.0),
                None => (336.0, 150.0),
            };
            let style = bubble_style(is_me, p).p(5.0).pb(6.0).w(inner_w + 10.0);
            ui.container(style).children(|ui| {
                ui.container(
                    Style::column()
                        .w(inner_w)
                        .h(inner_h)
                        .rounded(11.0)
                        .overflow_hidden()
                        .border(1.0, p.line),
                )
                .children(|ui| {
                    let shown = if let Some(bitmap) = images.get(&message.id) {
                        ui.image(bitmap).size(inner_w, inner_h);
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
                let caption = card.caption.get(lang);
                ui.column()
                    .w_fill()
                    .px(7.0)
                    .pt(if caption.trim().is_empty() { 3.0 } else { 7.0 })
                    .gap(2.0)
                    .children(|ui| {
                        if !caption.trim().is_empty() {
                            ui.text(caption).text_size(12.5).text_color(p.ink);
                        }
                        ui.row()
                            .w_fill()
                            .justify_end()
                            .items_center()
                            .gap(4.0)
                            .children(|ui| {
                                ui.text(&message.time)
                                    .text_size(10.0)
                                    .text_color(p.muted)
                                    .tabular_nums(true);
                                message_status_ui(ui, message, is_me, p, lang, actions);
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
                    ui.row()
                        .w_fill()
                        .justify_end()
                        .items_center()
                        .gap(4.0)
                        .children(|ui| {
                            ui.text(&message.time)
                                .text_size(10.0)
                                .text_color(p.muted)
                                .tabular_nums(true);
                            message_status_ui(ui, message, is_me, p, lang, actions);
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
                    ui.row().self_end().items_center().gap(4.0).children(|ui| {
                        ui.text(&message.time)
                            .text_size(10.0)
                            .text_color(p.muted)
                            .tabular_nums(true);
                        message_status_ui(ui, message, is_me, p, lang, actions);
                    });
                });
        }
        MessageKind::Divider { .. } | MessageKind::Recalled => {}
    }
}

fn message_status_ui(
    ui: &mut Ui<'_>,
    message: &Message,
    is_me: bool,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<MsgAction>,
) {
    if !is_me {
        return;
    }
    match message.status {
        Some(MessageStatus::Sending) => {
            let (_, resp) = ui
                .container(
                    Style::row()
                        .size(15.0, 15.0)
                        .items_center()
                        .justify_center(),
                )
                .children_with_response(|ui| {
                    ui.spinner().size(12.0);
                });
            ui.tooltip(&resp, t(lang, "sending"));
        }
        Some(MessageStatus::Failed) => {
            let (_, resp) = ui
                .container(
                    Style::row()
                        .size(16.0, 16.0)
                        .items_center()
                        .justify_center(),
                )
                .children_with_response(|ui| {
                    ui.container(Style::row().size(9.0, 9.0).rounded(4.5).bg(p.danger));
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            ui.tooltip(&resp, t(lang, "send_failed_retry"));
            if resp.clicked() {
                actions.push(MsgAction::Retry(message.id.clone()));
            }
        }
        _ => {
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
        let is_demo_account = self.state.active_account().demo;
        let Some(chat) = self.state.active_chat() else {
            return;
        };
        let chat_topic_id = chat.topic_id.clone();
        let chat_id = chat.id.clone();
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
            self.ui.remark_editing = false;
            self.ui.tag_editing = false;
            self.ui.member_search.clear();
            self.ui.remark_input = chat
                .remark
                .as_ref()
                .map(|r| r.get(lang).to_string())
                .unwrap_or_default();
            self.ui.tag_input = chat
                .tag
                .as_ref()
                .map(|r| r.get(lang).to_string())
                .unwrap_or_default();
        }
        let mut remark_input = self.ui.remark_input.clone();
        let mut tag_input = self.ui.tag_input.clone();
        let mut member_search = self.ui.member_search.clone();
        let mut group_settings = self
            .ui
            .topic_settings
            .get(&chat.topic_id)
            .copied()
            .unwrap_or(GroupSettingsView {
                require_approval: false,
                allow_join: true,
                searchable: true,
            });
        let mut group_settings_changed = false;
        let mut remark_editing = self.ui.remark_editing;
        let mut tag_editing = self.ui.tag_editing;
        let mut open_profile: Option<String> = None;
        let mut pref_action: Option<PrefAction> = None;
        let account_id = self.state.active_account().id.clone();
        let is_real_account = self.state.active_account().real.is_some();
        let peer_id: Option<String> = if chat.kind == ChatKind::Direct && is_real_account {
            let me = self
                .state
                .active_account()
                .real
                .as_ref()
                .map(|r| r.user_id.clone())
                .unwrap_or_default();
            let parts: Vec<&str> = chat.topic_id.split(':').collect();
            if parts.len() >= 2 {
                parts
                    .into_iter()
                    .find(|part| *part != me)
                    .map(|part| part.to_string())
            } else if !chat.topic_id.is_empty() && chat.topic_id != me {
                Some(chat.topic_id.clone())
            } else {
                None
            }
        } else {
            None
        };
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
        let i_am_group_admin = group_members.as_deref().is_some_and(|members| {
            members
                .iter()
                .find(|m| m.is_me)
                .is_some_and(|m| m.is_admin || m.is_owner)
        });
        if chat.kind == ChatKind::Group
            && is_real_account
            && i_am_group_admin
            && !self.ui.knocks.contains_key(&chat.topic_id)
            && self.ui.knocks_loading.insert(chat.topic_id.clone())
        {
            if let Some(service) = &self.service {
                service.group_action(
                    &account_id,
                    &chat.topic_id,
                    crate::backend::GroupAction::LoadKnocks,
                );
            }
        }
        let group_knocks = self.ui.knocks.get(&chat.topic_id).cloned();
        let knocks_loading = self.ui.knocks_loading.contains(&chat.topic_id);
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
                            generic_profile(
                                ui,
                                &chat,
                                p,
                                lang,
                                compact,
                                is_demo_account,
                                &mut remark_input,
                                &mut tag_input,
                                &mut member_search,
                                &mut remark_editing,
                                &mut tag_editing,
                                &mut pref_action,
                                group_members.as_deref(),
                                members_loading,
                                group_knocks.as_deref(),
                                knocks_loading,
                                peer_id.as_deref(),
                                &mut group_settings,
                                &mut group_settings_changed,
                                &mut new_member,
                                &mut group_action,
                                &mut open_profile,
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
        if self.ui.tag_input != tag_input {
            self.ui.tag_input = tag_input;
        }
        self.ui.remark_editing = remark_editing;
        self.ui.tag_editing = tag_editing;
        self.ui.member_search = member_search;
        if group_settings_changed {
            self.ui
                .topic_settings
                .insert(chat_topic_id.clone(), group_settings);
            if is_real_account {
                if let Some(service) = &self.service {
                    service.update_topic_settings(
                        &account_id,
                        &chat_topic_id,
                        !group_settings.allow_join,
                        group_settings.require_approval,
                        group_settings.searchable,
                    );
                }
            }
            ui.toast(t(lang, "group_settings_saved"));
        }
        if let Some(action) = pref_action {
            self.apply_chat_pref(ui, lang, action);
        }
        if let Some(user_id) = open_profile {
            self.open_user_profile(&user_id);
        }
        self.ui.new_member = new_member;
        if let Some(action) = group_action {
            match action {
                GroupUiAction::Remove(user_id) => {
                    self.ui.confirm = Some(ConfirmAction::RemoveMember {
                        account_id: account_id.clone(),
                        topic_id: chat_topic_id.clone(),
                        user_id,
                    });
                }
                GroupUiAction::Dismiss => {
                    self.ui.confirm = Some(ConfirmAction::DismissGroup {
                        account_id: account_id.clone(),
                        topic_id: chat_topic_id.clone(),
                        chat_id: chat_id.clone(),
                    });
                }
                GroupUiAction::Leave => {
                    self.ui.confirm = Some(ConfirmAction::LeaveGroup {
                        account_id: account_id.clone(),
                        topic_id: chat_topic_id.clone(),
                        chat_id: chat_id.clone(),
                    });
                }
                other => {
                    self.apply_group_action(ui, &account_id, &chat_topic_id, other);
                }
            }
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
            GroupUiAction::AcceptKnock(user_id) => B::AcceptKnock(user_id),
            GroupUiAction::RejectKnock(user_id) => B::RejectKnock(user_id),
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
                let Some(chat) = self.state.active_account().chat(&chat_id).cloned() else {
                    self.ui.remark_editing = false;
                    return;
                };
                let current = chat
                    .remark
                    .as_ref()
                    .map(|r| r.zh.trim().to_string())
                    .unwrap_or_default();
                let text = self.ui.remark_input.trim().to_string();
                self.ui.remark_editing = false;
                if text == current {
                    return;
                }
                let remark = if text.is_empty() { None } else { Some(text) };
                self.state.set_chat_remark(&chat_id, remark.clone());
                if is_real {
                    if let Some(service) = self.service.as_ref() {
                        service.set_remark(&account_id, &chat.topic_id, remark);
                    }
                }
                ui.toast(t(lang, "remark_saved"));
            }
            PrefAction::SaveTag(chat_id) => {
                let Some(chat) = self.state.active_account().chat(&chat_id).cloned() else {
                    self.ui.tag_editing = false;
                    return;
                };
                let current = chat
                    .tag
                    .as_ref()
                    .map(|r| r.zh.trim().to_string())
                    .unwrap_or_default();
                let text = self.ui.tag_input.trim().to_string();
                self.ui.tag_editing = false;
                if text == current {
                    return;
                }
                let tag = if text.is_empty() { None } else { Some(text) };
                self.state.set_chat_tag(&chat_id, tag.clone());
                if is_real {
                    if let Some(service) = self.service.as_ref() {
                        service.set_tag(&account_id, &chat.topic_id, tag);
                    }
                }
                ui.toast(t(lang, "tag_saved"));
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

fn preference_toggle(ui: &mut Ui<'_>, icon: IconName, label: &str, on: bool, p: &Palette) -> bool {
    let palette = *p;
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(36.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .bg(p.surface2)
                .border(1.0, p.line)
                .rounded(10.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(14.0)
                .text_color(if on { p.accent_strong } else { p.muted });
            ui.text(label)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { p.ink } else { p.ink2 })
                .w_fill();
            ui.canvas(38.0, 22.0).paint(move |paint| {
                let (w, h) = paint.size();
                paint.rounded(
                    cpui::Rect::new(0.0, 0.0, w, h),
                    h / 2.0,
                    if on {
                        palette.accent
                    } else {
                        palette.line_strong
                    },
                );
                let knob = h - 6.0;
                let x = if on { w - knob - 3.0 } else { 3.0 };
                paint.rounded(
                    cpui::Rect::new(x, 3.0, knob, knob),
                    knob / 2.0,
                    palette.paper,
                );
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn generic_profile(
    ui: &mut Ui<'_>,
    chat: &Chat,
    p: &Palette,
    lang: Lang,
    compact: bool,
    is_demo: bool,
    remark_input: &mut String,
    tag_input: &mut String,
    member_search: &mut String,
    remark_editing: &mut bool,
    tag_editing: &mut bool,
    pref_action: &mut Option<PrefAction>,
    group_members: Option<&[GroupMember]>,
    members_loading: bool,
    group_knocks: Option<&[crate::backend::GroupKnockView]>,
    knocks_loading: bool,
    peer_id: Option<&str>,
    group_settings: &mut GroupSettingsView,
    group_settings_changed: &mut bool,
    new_member: &mut String,
    group_action: &mut Option<GroupUiAction>,
    open_profile: &mut Option<String>,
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
            if let Some(peer) = peer_id {
                if ui
                    .button(t(lang, "view_profile"))
                    .ghost()
                    .small()
                    .icon(IconName::User)
                    .clicked()
                {
                    *open_profile = Some(peer.to_string());
                }
            }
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
        ui.column().w_fill().gap(6.0).children(|ui| {
            if preference_toggle(ui, IconName::Pin, t(lang, "pin_chat"), chat.pinned, p) {
                *pref_action = Some(PrefAction::TogglePin(chat.id.clone()));
            }
            if preference_toggle(
                ui,
                if chat.muted {
                    IconName::BellOff
                } else {
                    IconName::Bell
                },
                t(lang, "mute_chat"),
                chat.muted,
                p,
            ) {
                *pref_action = Some(PrefAction::ToggleMute(chat.id.clone()));
            }
        });
        ui.column().w_fill().gap(3.0).children(|ui| {
            if *remark_editing {
                let resp = ui
                    .text_input(remark_input)
                    .placeholder(t(lang, "remark"))
                    .small()
                    .w_fill()
                    .autofocus()
                    .response();
                if resp.submitted() || resp.lost_focus() {
                    *remark_editing = false;
                    *pref_action = Some(PrefAction::SaveRemark(chat.id.clone()));
                }
                ui.text(t(lang, "edit_save_hint"))
                    .text_size(9.5)
                    .text_color(p.faint);
            } else {
                let current = chat
                    .remark
                    .as_ref()
                    .map(|r| r.get(lang).to_string())
                    .unwrap_or_default();
                let placeholder = current.trim().is_empty();
                let shown = if placeholder {
                    t(lang, "remark_placeholder").to_string()
                } else {
                    current.clone()
                };
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .min_h(32.0)
                            .px(9.0)
                            .gap(6.0)
                            .items_center()
                            .bg(p.surface2)
                            .border(1.0, p.line)
                            .rounded(9.0),
                    )
                    .children_with_response(|ui| {
                        ui.text(t(lang, "remark"))
                            .text_size(10.0)
                            .text_color(p.muted);
                        ui.text(shown)
                            .text_size(11.5)
                            .text_color(if placeholder { p.faint } else { p.ink })
                            .w_fill()
                            .truncate();
                        ui.icon(IconName::Edit).size(12.0).text_color(p.faint);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *remark_editing = true;
                    *remark_input = current;
                }
            }
        });
        ui.column().w_fill().gap(3.0).children(|ui| {
            if *tag_editing {
                let resp = ui
                    .text_input(tag_input)
                    .placeholder(t(lang, "tag_placeholder"))
                    .small()
                    .w_fill()
                    .autofocus()
                    .response();
                if resp.submitted() || resp.lost_focus() {
                    *tag_editing = false;
                    *pref_action = Some(PrefAction::SaveTag(chat.id.clone()));
                }
                ui.text(t(lang, "edit_save_hint"))
                    .text_size(9.5)
                    .text_color(p.faint);
            } else {
                let current = chat
                    .tag
                    .as_ref()
                    .map(|r| r.get(lang).to_string())
                    .unwrap_or_default();
                let placeholder = current.trim().is_empty();
                let shown = if placeholder {
                    t(lang, "tag_placeholder").to_string()
                } else {
                    current.clone()
                };
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .min_h(32.0)
                            .px(9.0)
                            .gap(6.0)
                            .items_center()
                            .bg(p.surface2)
                            .border(1.0, p.line)
                            .rounded(9.0),
                    )
                    .children_with_response(|ui| {
                        ui.text(t(lang, "tag")).text_size(10.0).text_color(p.muted);
                        ui.text(shown)
                            .text_size(11.5)
                            .text_color(if placeholder {
                                p.faint
                            } else {
                                p.accent_strong
                            })
                            .w_fill()
                            .truncate();
                        ui.icon(IconName::Edit).size(12.0).text_color(p.faint);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *tag_editing = true;
                    *tag_input = current;
                }
            }
        });
    });
    let mut group_admin = false;
    if !is_demo && chat.kind == ChatKind::Group {
        ui.column().w_fill().gap(7.0).children(|ui| {
            panel_section_label(ui, t(lang, "group_members"), None, p, &mut false);
            let members = group_members.unwrap_or(&[]);
            let me = members.iter().find(|m| m.is_me);
            let i_am_owner = me.is_some_and(|m| m.is_owner);
            let i_am_admin = me.is_some_and(|m| m.is_admin || m.is_owner);
            group_admin = i_am_admin;
            ui.container(
                Style::row()
                    .w_fill()
                    .h(32.0)
                    .px(8.0)
                    .gap(6.0)
                    .items_center()
                    .bg(p.surface2)
                    .border(1.0, p.line)
                    .rounded(9.0),
            )
            .children(|ui| {
                ui.icon(IconName::Search).size(13.0).text_color(p.muted);
                ui.text_input(member_search)
                    .placeholder(t(lang, "member_search_placeholder"))
                    .small()
                    .unframed()
                    .w_fill();
            });
            if members_loading && group_members.is_none() {
                ui.text("…").text_size(12.0).text_color(p.muted);
            } else {
                let query = member_search.trim().to_lowercase();
                let filtered: Vec<&GroupMember> = members
                    .iter()
                    .filter(|member| {
                        query.is_empty()
                            || member.user_id.to_lowercase().contains(&query)
                            || member.name.get(lang).to_lowercase().contains(&query)
                    })
                    .collect();
                if filtered.is_empty() {
                    ui.text(t(lang, "no_members_found"))
                        .text_size(11.0)
                        .text_color(p.muted);
                } else {
                    ui.scroll()
                        .w_fill()
                        .max_h(260.0)
                        .scrollbar(Scrollbar::Auto)
                        .children(|ui| {
                            ui.column().w_fill().gap(4.0).children(|ui| {
                                for member in filtered {
                                    let mut action_clicked = false;
                                    let (_, row_resp) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .px(4.0)
                                                .py(4.0)
                                                .gap(8.0)
                                                .items_center()
                                                .bg(p.paper)
                                                .border(1.0, p.line)
                                                .rounded(9.0),
                                        )
                                        .children_with_response(|ui| {
                                            let avatar = Avatar::Initials {
                                                initials: L::same(first_letter(
                                                    member.name.get(lang),
                                                )),
                                                hue: Hue::from_seed(&member.user_id),
                                            };
                                            draw_avatar(ui, &avatar, 26.0, p.paper, p);
                                            ui.column().w_fill().gap(0.0).children(|ui| {
                                                ui.row().items_center().gap(4.0).children(|ui| {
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
                                                        ui.text(t(lang, "you"))
                                                            .text_size(9.0)
                                                            .text_color(p.muted);
                                                    }
                                                });
                                                if member.name.get(lang) != member.user_id {
                                                    ui.text(&member.user_id)
                                                        .text_size(9.5)
                                                        .text_color(p.muted)
                                                        .truncate();
                                                }
                                            });
                                            ui.row().gap(1.0).items_center().children(|ui| {
                                                if i_am_admin && !member.is_owner && !member.is_me {
                                                    if mini_icon_button(
                                                        ui,
                                                        IconName::UserMinus,
                                                        t(lang, "remove"),
                                                        p,
                                                        false,
                                                    ) {
                                                        *group_action =
                                                            Some(GroupUiAction::Remove(
                                                                member.user_id.clone(),
                                                            ));
                                                        action_clicked = true;
                                                    }
                                                }
                                                if i_am_owner && !member.is_owner && !member.is_me {
                                                    if mini_icon_button(
                                                        ui,
                                                        IconName::Star,
                                                        t(
                                                            lang,
                                                            if member.is_admin {
                                                                "revoke_admin"
                                                            } else {
                                                                "make_admin"
                                                            },
                                                        ),
                                                        p,
                                                        member.is_admin,
                                                    ) {
                                                        *group_action =
                                                            Some(GroupUiAction::SetAdmin {
                                                                user_id: member.user_id.clone(),
                                                                admin: !member.is_admin,
                                                            });
                                                        action_clicked = true;
                                                    }
                                                    if mini_icon_button(
                                                        ui,
                                                        IconName::Award,
                                                        t(lang, "transfer_owner"),
                                                        p,
                                                        false,
                                                    ) {
                                                        *group_action =
                                                            Some(GroupUiAction::Transfer(
                                                                member.user_id.clone(),
                                                            ));
                                                        action_clicked = true;
                                                    }
                                                }
                                            });
                                        });
                                    if row_resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if row_resp.clicked() && !action_clicked {
                                        *open_profile = Some(member.user_id.clone());
                                    }
                                }
                            });
                        });
                }
            }
            if i_am_owner {
                ui.column().w_fill().gap(6.0).children(|ui| {
                    panel_section_label(ui, t(lang, "group_privacy"), None, p, &mut false);
                    if preference_toggle(
                        ui,
                        IconName::Shield,
                        t(lang, "require_approval"),
                        group_settings.require_approval,
                        p,
                    ) {
                        group_settings.require_approval = !group_settings.require_approval;
                        *group_settings_changed = true;
                    }
                    if preference_toggle(
                        ui,
                        IconName::UserPlus,
                        t(lang, "allow_join_requests"),
                        group_settings.allow_join,
                        p,
                    ) {
                        group_settings.allow_join = !group_settings.allow_join;
                        *group_settings_changed = true;
                    }
                    if preference_toggle(
                        ui,
                        IconName::Search,
                        t(lang, "searchable_group"),
                        group_settings.searchable,
                        p,
                    ) {
                        group_settings.searchable = !group_settings.searchable;
                        *group_settings_changed = true;
                    }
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
                                *new_member = String::new();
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
        if group_admin {
            ui.column().w_fill().gap(7.0).children(|ui| {
                panel_section_label(ui, t(lang, "join_requests"), None, p, &mut false);
                if knocks_loading && group_knocks.is_none() {
                    ui.text("…").text_size(12.0).text_color(p.muted);
                }
                let knocks = group_knocks.unwrap_or(&[]);
                if knocks.is_empty() && !knocks_loading {
                    ui.text(t(lang, "no_join_requests"))
                        .text_size(11.0)
                        .text_color(p.muted);
                }
                for knock in knocks {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .gap(4.0)
                            .p(8.0)
                            .bg(p.surface2)
                            .border(1.0, p.line)
                            .rounded(10.0),
                    )
                    .children(|ui| {
                        ui.text(&knock.user_id)
                            .text_size(11.5)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate();
                        if !knock.message.trim().is_empty() {
                            ui.text(&knock.message).text_size(10.5).text_color(p.muted);
                        }
                        ui.row().w_fill().gap(4.0).justify_end().children(|ui| {
                            if ui.button(t(lang, "reject")).link().small().clicked() {
                                *group_action =
                                    Some(GroupUiAction::RejectKnock(knock.user_id.clone()));
                            }
                            if ui.button(t(lang, "accept")).outline().small().clicked() {
                                *group_action =
                                    Some(GroupUiAction::AcceptKnock(knock.user_id.clone()));
                            }
                        });
                    });
                }
            });
        }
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
    fn open_user_profile(&mut self, user_id: &str) {
        let account_id = self.state.active_account().id.clone();
        self.ui.settings_open = false;
        self.ui.contacts_open = true;
        self.ui.profile_mode = true;
        self.ui.contact_query = user_id.to_string();
        self.ui.contact_result = None;
        self.ui.contact_error = None;
        self.ui.contact_busy = self.service.is_some();
        if let Some(service) = &self.service {
            service.lookup_user(&account_id, user_id);
        }
    }

    fn contact_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut query = self.ui.contact_query.clone();
        let busy = self.ui.contact_busy;
        let result = self.ui.contact_result.clone();
        let error = self.ui.contact_error.clone();
        let mut lookup = false;
        let mut set_contact: Option<bool> = None;
        let mut remove_contact_request = false;
        let mut start_chat = false;
        let profile_mode = self.ui.profile_mode;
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
                            ui.text(if profile_mode {
                                t(lang, "user_profile")
                            } else {
                                t(lang, "add_contact")
                            })
                            .text_size(18.0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    ui.text(t(lang, "contacts_hint"))
                        .text_size(11.5)
                        .text_color(p.muted);
                    form_field(ui, t(lang, "contact_id"), &mut query, false, p);
                    if let Some(user) = &result {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .gap(8.0)
                                .p(11.0)
                                .bg(p.surface2)
                                .border(1.0, p.line)
                                .rounded(11.0),
                        )
                        .children(|ui| {
                            ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                                let initials = L::same(first_letter(&user.name));
                                let avatar = Avatar::Initials {
                                    initials,
                                    hue: Hue::from_seed(&user.user_id),
                                };
                                draw_avatar(ui, &avatar, 38.0, p.surface2, p);
                                ui.column().w_fill().gap(1.0).children(|ui| {
                                    if user.name != user.user_id {
                                        ui.text(&user.name)
                                            .text_size(13.0)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .truncate();
                                        ui.text(&user.user_id)
                                            .text_size(10.5)
                                            .text_color(p.muted)
                                            .truncate();
                                    } else {
                                        ui.text(&user.user_id)
                                            .text_size(13.0)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .truncate();
                                    }
                                });
                                ui.container(
                                    Style::row()
                                        .h(22.0)
                                        .px(8.0)
                                        .items_center()
                                        .bg(if user.is_contact {
                                            p.accent_soft
                                        } else {
                                            p.surface3
                                        })
                                        .rounded(99.0),
                                )
                                .children(|ui| {
                                    ui.text(if user.is_contact {
                                        t(lang, "contact_present")
                                    } else {
                                        t(lang, "contact_absent")
                                    })
                                    .text_size(9.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(
                                        if user.is_contact {
                                            p.accent_strong
                                        } else {
                                            p.muted
                                        },
                                    );
                                });
                            });
                            if !user.remark.trim().is_empty() {
                                ui.text(format!("{}: {}", t(lang, "remark"), user.remark))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                            }
                        });
                    }
                    if let Some(error) = &error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    let can_lookup = !query.trim().is_empty() && !busy;
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_end()
                        .gap(8.0)
                        .pt(4.0)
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
                            if let Some(user) = &result {
                                if self.state.active_account().real.is_some()
                                    && ui
                                        .button(t(lang, "start_chat"))
                                        .outline()
                                        .small()
                                        .disabled(busy)
                                        .clicked()
                                {
                                    start_chat = true;
                                }
                                let _ = user;
                                if user.is_contact {
                                    if ui
                                        .button(t(lang, "remove_contact"))
                                        .outline()
                                        .small()
                                        .disabled(busy)
                                        .clicked()
                                    {
                                        remove_contact_request = true;
                                    }
                                } else if ui
                                    .button(t(lang, "add_contact"))
                                    .primary()
                                    .small()
                                    .disabled(busy)
                                    .clicked()
                                {
                                    set_contact = Some(true);
                                }
                            }
                            if ui
                                .button(t(lang, "group_lookup"))
                                .outline()
                                .small()
                                .disabled(!can_lookup)
                                .loading(busy)
                                .clicked()
                            {
                                lookup = true;
                            }
                        });
                });
            });
        self.ui.contact_query = query;
        if close && !busy {
            self.ui.contacts_open = false;
            self.ui.contact_error = None;
        }
        let account_id = self.state.active_account().id.clone();
        if remove_contact_request && !busy {
            if let Some(user) = &self.ui.contact_result {
                self.ui.confirm = Some(ConfirmAction::RemoveContact {
                    account_id: account_id.clone(),
                    user_id: user.user_id.clone(),
                });
            }
        }
        if lookup && !busy && !self.ui.contact_query.trim().is_empty() {
            self.ui.contact_busy = true;
            self.ui.contact_error = None;
            if let Some(service) = &self.service {
                service.lookup_user(&account_id, self.ui.contact_query.trim());
            }
        } else if let Some(contact) = set_contact {
            if let Some(user) = &self.ui.contact_result {
                let user_id = user.user_id.clone();
                self.ui.contact_busy = true;
                self.ui.contact_error = None;
                if let Some(service) = &self.service {
                    service.set_contact(&account_id, &user_id, contact);
                }
            }
        } else if start_chat {
            if let Some(user) = &self.ui.contact_result {
                let user_id = user.user_id.clone();
                if let Some(service) = &self.service {
                    service.open_direct_chat(&account_id, &user_id);
                    self.ui.contacts_open = false;
                    self.ui.profile_mode = false;
                }
            }
        }
        if close && !busy {
            self.ui.profile_mode = false;
        }
    }

    fn join_group_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut topic_id = self.ui.join_topic_id.clone();
        let mut message = self.ui.join_message.clone();
        let mut close = false;
        let mut lookup = false;
        let mut join = false;
        let busy = self.ui.join_busy;
        let lookup_result = self.ui.join_lookup.clone();
        let error = self.ui.join_error.clone();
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
                            ui.text(t(lang, "find_group"))
                                .text_size(18.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    ui.text(t(lang, "find_group_tip"))
                        .text_size(11.5)
                        .text_color(p.muted);
                    form_field(ui, t(lang, "group_id"), &mut topic_id, false, p);
                    form_field(ui, t(lang, "join_message"), &mut message, false, p);
                    if let Some((name, members)) = lookup_result {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .gap(2.0)
                                .p(10.0)
                                .bg(p.surface2)
                                .border(1.0, p.line)
                                .rounded(10.0),
                        )
                        .children(|ui| {
                            ui.text(name)
                                .text_size(13.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .truncate();
                            ui.text(format!(
                                "{} · {} {}",
                                t(lang, "group_chat"),
                                members,
                                t(lang, "members")
                            ))
                            .text_size(11.0)
                            .text_color(p.muted);
                        });
                    }
                    if let Some(error) = &error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    let can_submit = !topic_id.trim().is_empty() && !busy;
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_end()
                        .gap(8.0)
                        .pt(4.0)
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
                            if ui
                                .button(t(lang, "group_lookup"))
                                .outline()
                                .small()
                                .disabled(!can_submit)
                                .clicked()
                            {
                                lookup = true;
                            }
                            if ui
                                .button(t(lang, "join_group"))
                                .primary()
                                .small()
                                .disabled(!can_submit)
                                .loading(busy)
                                .clicked()
                            {
                                join = true;
                            }
                        });
                });
            });
        self.ui.join_topic_id = topic_id;
        self.ui.join_message = message;
        if close && !busy {
            self.ui.join_open = false;
            self.ui.join_error = None;
        }
        let account_id = self.state.active_account().id.clone();
        if lookup && !busy && !self.ui.join_topic_id.trim().is_empty() {
            self.ui.join_busy = true;
            self.ui.join_error = None;
            if let Some(service) = &self.service {
                service.lookup_topic(&account_id, self.ui.join_topic_id.trim());
            }
        } else if join && !busy && !self.ui.join_topic_id.trim().is_empty() {
            self.ui.join_busy = true;
            self.ui.join_error = None;
            if let Some(service) = &self.service {
                service.join_topic(
                    &account_id,
                    self.ui.join_topic_id.trim(),
                    self.ui.join_message.trim(),
                );
            }
        }
    }

    fn clear_chat_local(&mut self, account_id: &str, topic_id: &str) {
        if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
            if let Some(chat) = account.chats.iter_mut().find(|c| c.topic_id == topic_id) {
                for message in chat.messages.drain(..) {
                    self.ui.loaded_images.remove(&message.id);
                }
                chat.preview = L::same("");
                chat.time = L::same("");
                chat.reply_to = None;
                chat.unread = 0;
                chat.picker_for = None;
            }
        }
        self.cancel_selection();
    }

    fn remove_chat_local(&mut self, account_id: &str, topic_id: &str) {
        if let Some(account) = self.state.accounts.iter_mut().find(|a| a.id == account_id) {
            if let Some(index) = account.chats.iter().position(|c| c.topic_id == topic_id) {
                let removed = account.chats.remove(index);
                for message in &removed.messages {
                    self.ui.loaded_images.remove(&message.id);
                }
                if account.active_chat.as_deref() == Some(removed.id.as_str()) {
                    account.active_chat = account.chats.first().map(|c| c.id.clone());
                }
            }
        }
        self.ui.member_lists.remove(topic_id);
        self.ui.knocks.remove(topic_id);
        self.ui.knocks_loading.remove(topic_id);
        self.ui.remark_for = None;
        self.ui.remark_editing = false;
        self.ui.tag_editing = false;
        self.cancel_selection();
    }

    fn remove_account_ui(&mut self, index: usize) {
        if self.state.remove_account(index) {
            self.stop_voice();
        }
    }

    fn confirm_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let Some(action) = self.ui.confirm.clone() else {
            return;
        };
        let (title, icon, detail, confirm_label, danger) = match &action {
            ConfirmAction::ClearMessages {
                account_id,
                chat_id,
                ..
            } => {
                let name = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == *account_id)
                    .and_then(|a| a.chat(chat_id))
                    .map(|c| c.display_name(lang).to_string())
                    .unwrap_or_default();
                (
                    t(lang, "clear_messages_confirm").to_string(),
                    IconName::Eraser,
                    format!("{} · {}", name, t(lang, "clear_messages_detail")),
                    t(lang, "clear_messages").to_string(),
                    true,
                )
            }
            ConfirmAction::DeleteConversation {
                account_id,
                chat_id,
                ..
            } => {
                let name = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == *account_id)
                    .and_then(|a| a.chat(chat_id))
                    .map(|c| c.display_name(lang).to_string())
                    .unwrap_or_default();
                (
                    t(lang, "delete_chat_confirm").to_string(),
                    IconName::Trash,
                    format!("{} · {}", name, t(lang, "delete_chat_detail")),
                    t(lang, "delete_chat").to_string(),
                    true,
                )
            }
            ConfirmAction::RemoveAccount { index, account_id } => {
                let name = self
                    .state
                    .accounts
                    .get(*index)
                    .filter(|a| a.id == *account_id)
                    .or_else(|| self.state.accounts.iter().find(|a| a.id == *account_id))
                    .map(|a| a.name.get(lang).to_string())
                    .unwrap_or_default();
                (
                    t(lang, "remove_account_title").to_string(),
                    IconName::Trash,
                    format!("{} · {}", name, t(lang, "remove_account_detail")),
                    t(lang, "remove_account_confirm").to_string(),
                    true,
                )
            }
            ConfirmAction::DeleteTag { tag } => {
                let label = self
                    .state
                    .active_account()
                    .chats
                    .iter()
                    .find_map(|c| c.tag.as_ref().filter(|t| t.zh == *tag))
                    .map(|t| t.get(lang).to_string())
                    .unwrap_or_else(|| tag.clone());
                (
                    t(lang, "delete_tag_confirm").to_string(),
                    IconName::Trash,
                    format!("{} · {}", label, t(lang, "delete_tag_detail")),
                    t(lang, "delete").to_string(),
                    true,
                )
            }
            ConfirmAction::RemoveContact { user_id, .. } => (
                t(lang, "remove_contact_confirm").to_string(),
                IconName::UserMinus,
                format!("{} · {}", user_id, t(lang, "remove_contact_detail")),
                t(lang, "remove_contact").to_string(),
                true,
            ),
            ConfirmAction::RemoveMember { user_id, .. } => (
                t(lang, "remove_member_confirm").to_string(),
                IconName::UserMinus,
                format!("{} · {}", user_id, t(lang, "remove_member_detail")),
                t(lang, "remove").to_string(),
                true,
            ),
            ConfirmAction::DismissGroup {
                account_id,
                chat_id,
                ..
            } => {
                let name = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == *account_id)
                    .and_then(|a| a.chat(chat_id))
                    .map(|c| c.display_name(lang).to_string())
                    .unwrap_or_default();
                (
                    t(lang, "dismiss_group_confirm").to_string(),
                    IconName::Trash,
                    format!("{} · {}", name, t(lang, "dismiss_group_detail")),
                    t(lang, "dismiss_group").to_string(),
                    true,
                )
            }
            ConfirmAction::LeaveGroup {
                account_id,
                chat_id,
                ..
            } => {
                let name = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == *account_id)
                    .and_then(|a| a.chat(chat_id))
                    .map(|c| c.display_name(lang).to_string())
                    .unwrap_or_default();
                (
                    t(lang, "leave_group_confirm").to_string(),
                    IconName::Alert,
                    format!("{} · {}", name, t(lang, "leave_group_detail")),
                    t(lang, "leave_group").to_string(),
                    true,
                )
            }
            ConfirmAction::BotAction {
                title,
                detail,
                label,
                danger,
                ..
            } => (
                t(lang, "bot_action_confirm_title").to_string(),
                IconName::Zap,
                format!("{} · {}", title, detail),
                label.clone(),
                *danger,
            ),
            ConfirmAction::RemoveBackground => (
                t(lang, "remove_background_confirm").to_string(),
                IconName::Image,
                t(lang, "remove_background_detail").to_string(),
                t(lang, "remove_image").to_string(),
                false,
            ),
        };
        let scrim = if p.is_dark {
            Color::hex(0x000000).alpha(0.5)
        } else {
            Color::hex(0x081512).alpha(0.24)
        };
        let mut confirmed = false;
        let mut cancelled = false;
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
                        .gap(12.0)
                        .bg(p.surface)
                        .border(1.0, p.line)
                        .rounded(18.0)
                        .shadow(32.0, 12.0, p.shadow),
                )
                .children(|ui| {
                    ui.row().w_fill().gap(10.0).items_start().children(|ui| {
                        ui.container(
                            Style::row()
                                .size(34.0, 34.0)
                                .items_center()
                                .justify_center()
                                .bg(if danger {
                                    p.danger.alpha(0.12)
                                } else {
                                    p.accent_soft
                                })
                                .rounded(10.0),
                        )
                        .children(|ui| {
                            ui.icon(icon).size(17.0).text_color(if danger {
                                p.danger
                            } else {
                                p.accent_strong
                            });
                        });
                        ui.column().w_fill().gap(4.0).children(|ui| {
                            ui.text(title)
                                .text_size(15.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                            ui.text(detail).text_size(11.5).text_color(p.muted);
                        });
                        if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                            cancelled = true;
                        }
                    });
                    ui.row()
                        .w_fill()
                        .justify_end()
                        .gap(8.0)
                        .pt(4.0)
                        .children(|ui| {
                            if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                cancelled = true;
                            }
                            let button = ui.button(confirm_label).small();
                            let button = if danger {
                                button.danger()
                            } else {
                                button.primary()
                            };
                            if button.clicked() {
                                confirmed = true;
                            }
                        });
                });
            });
        if cancelled {
            self.ui.confirm = None;
            return;
        }
        if confirmed {
            self.ui.confirm = None;
            self.execute_confirm(ui, action);
        }
    }

    fn execute_confirm(&mut self, ui: &mut Ui<'_>, action: ConfirmAction) {
        let lang = self.state.lang;
        match action {
            ConfirmAction::ClearMessages {
                account_id,
                topic_id,
                ..
            } => {
                let is_real = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == account_id)
                    .is_some_and(|a| a.real.is_some());
                if is_real {
                    if let Some(service) = &self.service {
                        service.clear_chat(&account_id, &topic_id);
                    }
                } else {
                    self.clear_chat_local(&account_id, &topic_id);
                    ui.toast(t(lang, "clear_messages_done"));
                }
            }
            ConfirmAction::DeleteConversation {
                account_id,
                topic_id,
                ..
            } => {
                let is_real = self
                    .state
                    .accounts
                    .iter()
                    .find(|a| a.id == account_id)
                    .is_some_and(|a| a.real.is_some());
                if is_real {
                    if let Some(service) = &self.service {
                        service.remove_chat(&account_id, &topic_id);
                    }
                } else {
                    self.remove_chat_local(&account_id, &topic_id);
                    ui.toast(t(lang, "chat_deleted"));
                }
            }
            ConfirmAction::RemoveAccount { index, account_id } => {
                let idx = self
                    .state
                    .accounts
                    .iter()
                    .position(|a| a.id == account_id)
                    .unwrap_or(index);
                self.remove_account_ui(idx);
                self.persist();
            }
            ConfirmAction::DeleteTag { tag } => {
                self.delete_tag_across_chats(&tag);
                if self.ui.settings_tag_edit.as_deref() == Some(tag.as_str()) {
                    self.ui.settings_tag_edit = None;
                    self.ui.settings_tag_input.clear();
                }
                ui.toast(t(lang, "tag_deleted"));
            }
            ConfirmAction::RemoveContact {
                account_id,
                user_id,
            } => {
                self.ui.contact_busy = true;
                self.ui.contact_error = None;
                if let Some(service) = &self.service {
                    service.set_contact(&account_id, &user_id, false);
                }
            }
            ConfirmAction::RemoveMember {
                account_id,
                topic_id,
                user_id,
            } => {
                if let Some(service) = &self.service {
                    service.group_action(
                        &account_id,
                        &topic_id,
                        crate::backend::GroupAction::RemoveMember(user_id),
                    );
                }
            }
            ConfirmAction::DismissGroup {
                account_id,
                topic_id,
                ..
            } => {
                if let Some(service) = &self.service {
                    service.group_action(
                        &account_id,
                        &topic_id,
                        crate::backend::GroupAction::Dismiss,
                    );
                }
            }
            ConfirmAction::LeaveGroup {
                account_id,
                topic_id,
                ..
            } => {
                if let Some(service) = &self.service {
                    service.group_action(
                        &account_id,
                        &topic_id,
                        crate::backend::GroupAction::Leave,
                    );
                }
            }
            ConfirmAction::BotAction {
                message_id,
                action_id,
                value,
                ..
            } => {
                self.execute_bot_action(ui, message_id, action_id, value);
            }
            ConfirmAction::RemoveBackground => {
                self.chat_background_path.clear();
                self.chat_bg_source = None;
                self.chat_bg_cover = None;
                self.chat_bg_cover_size = (0, 0);
                self.persist();
            }
        }
    }

    fn rename_tag_across_chats(&mut self, old: &str, new: &str) {
        let is_real = self.state.active_account().real.is_some();
        let account_id = self.state.active_account().id.clone();
        let mut topics = Vec::new();
        if let Some(account) = self.state.accounts.get_mut(self.state.active_account) {
            for chat in &mut account.chats {
                if chat.tag.as_ref().is_some_and(|tag| tag.zh == old) {
                    chat.tag = Some(L::same(new));
                    topics.push(chat.topic_id.clone());
                }
            }
        }
        if self.state.tag_filter.as_deref() == Some(old) {
            self.state.tag_filter = Some(new.to_string());
        }
        if is_real {
            if let Some(service) = &self.service {
                for topic in topics {
                    service.set_tag(&account_id, &topic, Some(new.to_string()));
                }
            }
        }
    }

    fn delete_tag_across_chats(&mut self, old: &str) {
        let is_real = self.state.active_account().real.is_some();
        let account_id = self.state.active_account().id.clone();
        let mut topics = Vec::new();
        if let Some(account) = self.state.accounts.get_mut(self.state.active_account) {
            for chat in &mut account.chats {
                if chat.tag.as_ref().is_some_and(|tag| tag.zh == old) {
                    chat.tag = None;
                    topics.push(chat.topic_id.clone());
                }
            }
        }
        if self.state.tag_filter.as_deref() == Some(old) {
            self.state.tag_filter = None;
        }
        if is_real {
            if let Some(service) = &self.service {
                for topic in topics {
                    service.set_tag(&account_id, &topic, None);
                }
            }
        }
    }

    fn settings_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let theme = self.state.theme;
        let settings_boot = bootstrap::load();
        let settings_oem_custom = !settings_boot
            .oem_name()
            .eq_ignore_ascii_case(bootstrap::DEFAULT_OEM_NAME);
        let settings_about_line = settings_boot
            .product_note
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if settings_oem_custom {
                    match lang {
                        Lang::Zh => format!("{} · 原生客户端", settings_boot.oem_name()),
                        Lang::En => format!("{} · native client", settings_boot.oem_name()),
                    }
                } else {
                    t(lang, "about").to_string()
                }
            });
        let accounts = self.state.accounts.clone();
        let active_account_index = self.state.active_account;
        let active_account = self.state.active_account().clone();
        if active_account.real.is_some()
            && self.ui.profile_name_for.as_deref() != Some(active_account.id.as_str())
        {
            self.ui.profile_name_for = Some(active_account.id.clone());
            self.ui.profile_name_input = active_account.name.get(lang).to_string();
        }
        let mut profile_name_input = self.ui.profile_name_input.clone();
        let mut save_profile_name = false;
        let mut choose_avatar = false;
        let avatar_to_load: Option<PathBuf> = ui
            .file_dialog_result("avatar-file")
            .and_then(|paths| paths.first().cloned());
        let mut ask_confirm: Option<ConfirmAction> = None;
        let mut set_theme: Option<ThemeMode> = None;
        let mut set_lang: Option<Lang> = None;
        let mut search_shortcut = self.search_shortcut.clone();
        let mut select_shortcut = self.select_shortcut.clone();
        let orig_search_shortcut = search_shortcut.clone();
        let orig_select_shortcut = select_shortcut.clone();
        let mut switch_to: Option<usize> = None;
        let mut sync_account: Option<String> = None;
        let mut close = false;
        let mut choose_background = false;
        let mut rename_clicked: Option<String> = None;
        let mut open_contacts = false;
        let mut tag_edit_finished: Option<(String, String)> = None;
        let mut settings_tab = self.ui.settings_tab;
        let editing_tag = self.ui.settings_tag_edit.clone();
        let mut tag_edit_input = self.ui.settings_tag_input.clone();
        let bg_to_load: Option<PathBuf> = ui
            .file_dialog_result("chat-bg")
            .and_then(|paths| paths.first().cloned());
        let download_dir_to_load: Option<PathBuf> = ui
            .file_dialog_result("download-folder")
            .and_then(|paths| paths.first().cloned());
        let sound_to_load: Option<PathBuf> = ui
            .file_dialog_result("sound-file")
            .and_then(|paths| paths.first().cloned());
        let mut download_dir = self.download_dir.clone();
        let mut notify_sound = self.notify_sound;
        let mut notify_sound_kind = self.notify_sound_kind.clone();
        let mut notify_sound_path = self.notify_sound_path.clone();
        let mut telemetry_enabled = self.telemetry_enabled;
        let mut update_auto_check = self.update_auto_check;
        let mut choose_download_folder = false;
        let mut open_download_folder = false;
        let mut reset_download_folder = false;
        let mut choose_sound = false;
        let mut preview_sound = false;
        let mut reset_sound = false;
        let mut check_update_clicked = false;
        let mut download_update_clicked = false;
        let mut open_update_file = false;
        let mut open_update_folder = false;
        let mut telemetry_test_clicked = false;
        let mut open_help_requested = false;
        let update_checking = self.ui.update_checking;
        let update_downloading = self.ui.update_downloading;
        let update_available = self.ui.update_available.clone();
        let update_downloaded = self.ui.update_downloaded.clone();
        let update_error = self.ui.update_error.clone();
        let update_uptodate = self.ui.update_uptodate;
        let mut tag_map: std::collections::BTreeMap<String, (L, usize, u32)> =
            std::collections::BTreeMap::new();
        for chat in &self.state.active_account().chats {
            if let Some(tag) = &chat.tag {
                let entry = tag_map
                    .entry(tag.zh.clone())
                    .or_insert_with(|| (tag.clone(), 0, 0));
                entry.1 += 1;
                entry.2 = entry.2.saturating_add(chat.unread);
            }
        }
        let tag_rows: Vec<(String, L, usize, u32)> = tag_map
            .into_iter()
            .map(|(key, (tag, chats, unread))| (key, tag, chats, unread))
            .collect();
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
                        .w(600.0)
                        .max_w(680.0)
                        .max_h(860.0)
                        .p(22.0)
                        .gap(12.0)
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
                    ui.row().w_fill().gap(2.0).items_center().children(|ui| {
                        for (value, key) in [
                            (SettingsTab::General, "settings_tab_general"),
                            (SettingsTab::Chat, "settings_tab_chat"),
                            (SettingsTab::Files, "settings_tab_files"),
                            (SettingsTab::Accounts, "settings_tab_accounts"),
                            (SettingsTab::Contacts, "settings_tab_contacts"),
                            (SettingsTab::Tags, "settings_tab_tags"),
                            (SettingsTab::About, "settings_tab_about"),
                        ] {
                            let active = settings_tab == value;
                            let (_, resp) = ui
                                .container(
                                    Style::column()
                                        .gap(4.0)
                                        .px(10.0)
                                        .pt(5.0)
                                        .pb(2.0)
                                        .items_center(),
                                )
                                .children_with_response(|ui| {
                                    ui.text(t(lang, key))
                                        .text_size(12.5)
                                        .font_weight(if active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if active { p.ink } else { p.muted });
                                    ui.container(Style::row().w(18.0).h(2.0).rounded(1.0).bg(
                                        if active {
                                            p.accent
                                        } else {
                                            Color::hex(0x000000).alpha(0.0)
                                        },
                                    ));
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                settings_tab = value;
                            }
                        }
                    });
                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));

                    ui.scroll().w_fill().max_h(620.0).children(|ui| {
                        ui.column().w_fill().gap(14.0).children(|ui| {
                            if settings_tab == SettingsTab::General {
                                section_heading(ui, t(lang, "appearance"), p);
                                ui.row().gap(8.0).children(|ui| {
                                    if choice_chip(
                                        ui,
                                        t(lang, "light"),
                                        theme == ThemeMode::Light,
                                        p,
                                    ) {
                                        set_theme = Some(ThemeMode::Light);
                                    }
                                    if choice_chip(ui, t(lang, "dark"), theme == ThemeMode::Dark, p)
                                    {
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
                            }
                            if settings_tab == SettingsTab::Chat {
                                section_heading(ui, t(lang, "chat_background"), p);
                                ui.row().w_fill().gap(10.0).items_center().children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w(96.0)
                                            .h(54.0)
                                            .items_center()
                                            .justify_center()
                                            .bg(p.surface2)
                                            .border(1.0, p.line)
                                            .rounded(9.0)
                                            .overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        if let Some(bg) = self.chat_bg_source.as_ref() {
                                            ui.image(bg).w(Sizing::FILL).h(Sizing::FILL);
                                        } else {
                                            ui.icon(IconName::Image).size(20.0).text_color(p.faint);
                                        }
                                    });
                                    ui.column().w_fill().gap(2.0).children(|ui| {
                                        let sub = if self.chat_background_path.trim().is_empty() {
                                            t(lang, "no_background").to_string()
                                        } else {
                                            std::path::Path::new(&self.chat_background_path)
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| {
                                                    self.chat_background_path.clone()
                                                })
                                        };
                                        ui.text(sub).text_size(11.5).text_color(p.ink).truncate();
                                        ui.row().gap(6.0).children(|ui| {
                                            if ui
                                                .button(t(lang, "choose_image"))
                                                .outline()
                                                .small()
                                                .clicked()
                                            {
                                                choose_background = true;
                                            }
                                            if !self.chat_background_path.trim().is_empty()
                                                && ui
                                                    .button(t(lang, "remove_image"))
                                                    .ghost()
                                                    .small()
                                                    .clicked()
                                            {
                                                ask_confirm = Some(ConfirmAction::RemoveBackground);
                                            }
                                        });
                                    });
                                });

                                section_heading(ui, t(lang, "shortcuts"), p);
                                ui.column().w_fill().gap(6.0).children(|ui| {
                                    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                        ui.text(t(lang, "shortcut_search"))
                                            .text_size(11.5)
                                            .text_color(p.ink2)
                                            .w(120.0);
                                        if choice_chip(
                                            ui,
                                            "Ctrl/⌘ K",
                                            search_shortcut == "mod+k",
                                            p,
                                        ) {
                                            search_shortcut = "mod+k".into();
                                        }
                                        if choice_chip(
                                            ui,
                                            "Ctrl/⌘ F",
                                            search_shortcut == "mod+f",
                                            p,
                                        ) {
                                            search_shortcut = "mod+f".into();
                                        }
                                    });
                                    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                        ui.text(t(lang, "shortcut_select"))
                                            .text_size(11.5)
                                            .text_color(p.ink2)
                                            .w(120.0);
                                        if choice_chip(
                                            ui,
                                            "Ctrl/⌘ ⇧ M",
                                            select_shortcut == "mod-shift-m",
                                            p,
                                        ) {
                                            select_shortcut = "mod-shift-m".into();
                                        }
                                        if choice_chip(
                                            ui,
                                            "Ctrl/⌘ ⇧ S",
                                            select_shortcut == "mod-shift-s",
                                            p,
                                        ) {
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
                            }
                            if settings_tab == SettingsTab::Files {
                                section_heading(ui, t(lang, "save_directory"), p);
                                let save_dir = platform::resolve_download_dir(&download_dir);
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .p(10.0)
                                        .gap(6.0)
                                        .bg(p.paper)
                                        .border(1.0, p.line)
                                        .rounded(11.0),
                                )
                                .children(|ui| {
                                    ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                        ui.icon(IconName::FolderOpen)
                                            .size(17.0)
                                            .text_color(p.accent_strong);
                                        ui.column().w_fill().gap(2.0).children(|ui| {
                                            ui.text(save_dir.to_string_lossy())
                                                .text_size(11.5)
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(p.ink)
                                                .truncate();
                                            if download_dir.trim().is_empty() {
                                                ui.text(t(lang, "default_directory"))
                                                    .text_size(10.0)
                                                    .text_color(p.muted);
                                            }
                                            ui.text(t(lang, "save_directory_hint"))
                                                .text_size(10.0)
                                                .text_color(p.muted);
                                        });
                                    });
                                    ui.row().w_fill().gap(6.0).children(|ui| {
                                        if ui
                                            .button(t(lang, "choose_folder"))
                                            .outline()
                                            .small()
                                            .icon(IconName::FolderOpen)
                                            .clicked()
                                        {
                                            choose_download_folder = true;
                                        }
                                        if ui
                                            .button(t(lang, "open_folder"))
                                            .outline()
                                            .small()
                                            .icon(IconName::Folder)
                                            .clicked()
                                        {
                                            open_download_folder = true;
                                        }
                                        if !download_dir.trim().is_empty()
                                            && ui
                                                .button(t(lang, "reset_default"))
                                                .ghost()
                                                .small()
                                                .clicked()
                                        {
                                            reset_download_folder = true;
                                        }
                                    });
                                });

                                section_heading(ui, t(lang, "notification_sound"), p);
                                if preference_toggle(
                                    ui,
                                    IconName::Bell,
                                    t(lang, "notification_sound"),
                                    notify_sound,
                                    p,
                                ) {
                                    notify_sound = !notify_sound;
                                }
                                ui.text(t(lang, "notification_sound_hint"))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                if notify_sound {
                                    ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                        for (value, key) in [
                                            ("chime", "sound_chime"),
                                            ("soft", "sound_soft"),
                                            ("alert", "sound_alert"),
                                        ] {
                                            if choice_chip(
                                                ui,
                                                t(lang, key),
                                                notify_sound_kind == value,
                                                p,
                                            ) {
                                                notify_sound_kind = value.into();
                                            }
                                        }
                                    });
                                    let custom_active = !notify_sound_path.trim().is_empty();
                                    ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                        ui.icon(if custom_active {
                                            IconName::Bell
                                        } else {
                                            IconName::Play
                                        })
                                        .size(13.0)
                                        .text_color(p.accent_strong);
                                        ui.text(if custom_active {
                                            t(lang, "sound_custom_active")
                                        } else {
                                            t(lang, "sound_builtin")
                                        })
                                        .text_size(11.0)
                                        .text_color(p.ink2)
                                        .w_fill()
                                        .truncate();
                                        if custom_active {
                                            ui.text(
                                                std::path::Path::new(&notify_sound_path)
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().to_string())
                                                    .unwrap_or_else(|| notify_sound_path.clone()),
                                            )
                                            .text_size(10.5)
                                            .text_color(p.muted)
                                            .truncate();
                                        }
                                    });
                                    ui.row().w_fill().gap(6.0).children(|ui| {
                                        if ui
                                            .button(t(lang, "sound_preview"))
                                            .outline()
                                            .small()
                                            .icon(IconName::Play)
                                            .clicked()
                                        {
                                            preview_sound = true;
                                        }
                                        if ui
                                            .button(t(lang, "sound_choose"))
                                            .outline()
                                            .small()
                                            .clicked()
                                        {
                                            choose_sound = true;
                                        }
                                        if custom_active
                                            && ui
                                                .button(t(lang, "sound_reset"))
                                                .ghost()
                                                .small()
                                                .clicked()
                                        {
                                            reset_sound = true;
                                        }
                                    });
                                }
                            }
                            if settings_tab == SettingsTab::About {
                                let boot = bootstrap::load();
                                section_heading(ui, t(lang, "current_version"), p);
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .p(11.0)
                                        .gap(3.0)
                                        .bg(p.paper)
                                        .border(1.0, p.line)
                                        .rounded(11.0),
                                )
                                .children(|ui| {
                                    ui.text(boot.brand_title())
                                        .text_size(15.0)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.ink);
                                    ui.text(build_info::short_version(lang))
                                        .text_size(11.0)
                                        .text_color(p.ink2);
                                    ui.text(format!(
                                        "{}: {}",
                                        t(lang, "oem_bootstrap"),
                                        boot.source
                                    ))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                });

                                section_heading(ui, t(lang, "update_section"), p);
                                if preference_toggle(
                                    ui,
                                    IconName::Download,
                                    t(lang, "update_auto_check"),
                                    update_auto_check,
                                    p,
                                ) {
                                    update_auto_check = !update_auto_check;
                                }
                                let update_url = boot.update_url();
                                if update_url.is_empty() {
                                    ui.text(t(lang, "update_not_configured"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                } else {
                                    ui.text(format!(
                                        "{}: {} · {}: {}",
                                        t(lang, "update_source"),
                                        update_url,
                                        t(lang, "update_channel"),
                                        boot.environment()
                                    ))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                    if update_checking {
                                        ui.row().gap(7.0).items_center().children(|ui| {
                                            ui.spinner().size(12.0);
                                            ui.text(t(lang, "checking_update"))
                                                .text_size(11.0)
                                                .text_color(p.ink2);
                                        });
                                    } else if update_downloading {
                                        ui.row().gap(7.0).items_center().children(|ui| {
                                            ui.spinner().size(12.0);
                                            ui.text(t(lang, "downloading_update"))
                                                .text_size(11.0)
                                                .text_color(p.ink2);
                                        });
                                    } else if let Some(error) = &update_error {
                                        ui.text(format!("{}: {error}", t(lang, "update_failed")))
                                            .text_size(11.0)
                                            .text_color(p.danger);
                                    } else if let Some(pending) = &update_downloaded {
                                        ui.text(format!(
                                            "{} · v{}",
                                            t(lang, "update_downloaded"),
                                            pending.version
                                        ))
                                        .text_size(12.0)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.accent_strong);
                                        if !pending.notes.trim().is_empty() {
                                            ui.text(format!(
                                                "{}: {}",
                                                t(lang, "update_notes"),
                                                pending.notes
                                            ))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                        }
                                    } else if let Some((info, forced)) = &update_available {
                                        ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                            ui.text(format!(
                                                "{} v{}",
                                                t(lang, "update_available"),
                                                info.version
                                            ))
                                            .text_size(12.0)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.accent_strong);
                                            if *forced {
                                                ui.container(
                                                    Style::row()
                                                        .h(18.0)
                                                        .px(6.0)
                                                        .items_center()
                                                        .bg(p.amber_soft)
                                                        .rounded(99.0),
                                                )
                                                .children(|ui| {
                                                    ui.text(t(lang, "update_forced"))
                                                        .text_size(9.0)
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.amber_ink);
                                                });
                                            }
                                        });
                                        if let Some(notes) = &info.notes {
                                            if !notes.trim().is_empty() {
                                                ui.text(format!(
                                                    "{}: {}",
                                                    t(lang, "update_notes"),
                                                    notes
                                                ))
                                                .text_size(10.5)
                                                .text_color(p.muted);
                                            }
                                        }
                                    } else if update_uptodate {
                                        ui.row().gap(6.0).items_center().children(|ui| {
                                            ui.icon(IconName::Check)
                                                .size(13.0)
                                                .text_color(p.accent_strong);
                                            ui.text(t(lang, "update_uptodate"))
                                                .text_size(11.0)
                                                .text_color(p.ink2);
                                        });
                                    }
                                    ui.row().w_fill().gap(6.0).pt(2.0).children(|ui| {
                                        if ui
                                            .button(t(lang, "check_update"))
                                            .outline()
                                            .small()
                                            .icon(IconName::Cloud)
                                            .loading(update_checking)
                                            .disabled(update_checking || update_downloading)
                                            .clicked()
                                        {
                                            check_update_clicked = true;
                                        }
                                        if let Some((info, _)) = &update_available {
                                            if !info.url.trim().is_empty()
                                                && info
                                                    .sha256
                                                    .as_deref()
                                                    .is_some_and(|v| !v.trim().is_empty())
                                                && ui
                                                    .button(t(lang, "download_update"))
                                                    .primary()
                                                    .small()
                                                    .icon(IconName::Download)
                                                    .loading(update_downloading)
                                                    .disabled(update_downloading || update_checking)
                                                    .clicked()
                                            {
                                                download_update_clicked = true;
                                            }
                                        }
                                        if let Some(pending) = &update_downloaded {
                                            if std::path::Path::new(&pending.path).is_file()
                                                && ui
                                                    .button(t(lang, "open_update_file"))
                                                    .primary()
                                                    .small()
                                                    .icon(IconName::FolderOpen)
                                                    .clicked()
                                            {
                                                open_update_file = true;
                                            }
                                            if ui
                                                .button(t(lang, "open_update_folder"))
                                                .outline()
                                                .small()
                                                .icon(IconName::Folder)
                                                .clicked()
                                            {
                                                open_update_folder = true;
                                            }
                                        }
                                    });
                                }

                                section_heading(ui, t(lang, "telemetry_section"), p);
                                let telemetry_url = boot.telemetry_url();
                                if telemetry_url.is_empty() {
                                    ui.text(t(lang, "telemetry_not_configured"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                } else {
                                    if preference_toggle(
                                        ui,
                                        IconName::Cloud,
                                        t(lang, "telemetry_enabled"),
                                        telemetry_enabled && boot.telemetry_enabled(),
                                        p,
                                    ) {
                                        telemetry_enabled = !telemetry_enabled;
                                    }
                                    ui.text(t(lang, "telemetry_hint"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                    ui.text(format!(
                                        "{}: {} · {}: {}",
                                        t(lang, "telemetry_source"),
                                        telemetry_url,
                                        t(lang, "telemetry_pending"),
                                        telemetry::pending_count()
                                    ))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                    if ui
                                        .button(t(lang, "telemetry_send_test"))
                                        .outline()
                                        .small()
                                        .disabled(!(telemetry_enabled && boot.telemetry_enabled()))
                                        .clicked()
                                    {
                                        telemetry_test_clicked = true;
                                    }
                                }
                                if let Some(help_url) = boot.help_url() {
                                    section_heading(ui, t(lang, "help_section"), p);
                                    ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                        ui.text(help_url)
                                            .text_size(10.5)
                                            .text_color(p.muted)
                                            .w_fill()
                                            .truncate();
                                        if ui
                                            .button(t(lang, "open_link"))
                                            .outline()
                                            .small()
                                            .clicked()
                                        {
                                            open_help_requested = true;
                                        }
                                    });
                                }
                            }
                            if settings_tab == SettingsTab::Accounts {
                                section_heading(ui, t(lang, "accounts"), p);
                                if active_account.real.is_some() {
                                    ui.container(
                                        Style::column()
                                            .w_fill()
                                            .p(11.0)
                                            .gap(8.0)
                                            .bg(p.paper)
                                            .border(1.0, p.line)
                                            .rounded(11.0),
                                    )
                                    .children(|ui| {
                                        ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                                            if let Some(bitmap) =
                                                self.ui.avatar_preview.get(&active_account.id)
                                            {
                                                ui.container(
                                                    Style::row()
                                                        .size(44.0, 44.0)
                                                        .rounded(22.0)
                                                        .overflow_hidden(),
                                                )
                                                .children(|ui| {
                                                    ui.image(bitmap).size(44.0, 44.0);
                                                });
                                            } else {
                                                let avatar = Avatar::Initials {
                                                    initials: active_account.initials.clone(),
                                                    hue: active_account.hue,
                                                };
                                                draw_avatar(ui, &avatar, 44.0, p.paper, p);
                                            }
                                            ui.column().w_fill().gap(1.0).children(|ui| {
                                                ui.text(t(lang, "account_profile"))
                                                    .text_size(10.5)
                                                    .text_color(p.muted);
                                                ui.text(active_account.name.get(lang))
                                                    .text_size(14.0)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.ink)
                                                    .truncate();
                                                let uid = active_account
                                                    .real
                                                    .as_ref()
                                                    .map(|r| r.user_id.clone())
                                                    .unwrap_or_default();
                                                ui.text(format!(
                                                    "{}: {}",
                                                    t(lang, "account_id_label"),
                                                    uid
                                                ))
                                                .text_size(10.5)
                                                .text_color(p.muted)
                                                .truncate();
                                                if !active_account.avatar_url.trim().is_empty() {
                                                    ui.text(&active_account.avatar_url)
                                                        .text_size(9.5)
                                                        .text_color(p.faint)
                                                        .truncate();
                                                }
                                            });
                                        });
                                        ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                            ui.text_input(&mut profile_name_input)
                                                .placeholder(t(lang, "display_name"))
                                                .small()
                                                .w_fill();
                                            let can_save = !self.ui.profile_updating
                                                && !profile_name_input.trim().is_empty()
                                                && profile_name_input.trim()
                                                    != active_account.name.get(lang);
                                            if ui
                                                .button(t(lang, "save_name"))
                                                .outline()
                                                .small()
                                                .disabled(!can_save)
                                                .clicked()
                                            {
                                                save_profile_name = true;
                                            }
                                        });
                                        ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                            if ui
                                                .button(t(lang, "set_avatar"))
                                                .outline()
                                                .small()
                                                .icon(IconName::Camera)
                                                .disabled(self.ui.profile_updating)
                                                .clicked()
                                            {
                                                choose_avatar = true;
                                            }
                                            if self.ui.profile_updating {
                                                ui.spinner().size(12.0);
                                            }
                                        });
                                    });
                                }
                                ui.column().w_fill().gap(6.0).children(|ui| {
                                    for (idx, account) in accounts.iter().enumerate() {
                                        let active = idx == active_account_index;
                                        let (status_key, status_color) = match &account.status {
                                            AccountStatus::Online => {
                                                ("status_online", p.accent_strong)
                                            }
                                            AccountStatus::Connecting => {
                                                ("status_connecting", p.amber_ink)
                                            }
                                            AccountStatus::Offline => ("status_offline", p.muted),
                                            AccountStatus::NeedsReauth => {
                                                ("status_needs_reauth", p.danger)
                                            }
                                            AccountStatus::Error(_) => ("status_error", p.danger),
                                        };
                                        let unread = account.unread_total();
                                        ui.container(
                                            Style::column()
                                                .w_fill()
                                                .p(10.0)
                                                .gap(5.0)
                                                .bg(if active { p.accent_soft } else { p.paper })
                                                .border(1.0, if active { p.accent } else { p.line })
                                                .rounded(11.0),
                                        )
                                        .children(|ui| {
                                            ui.row().w_fill().gap(10.0).items_center().children(
                                                |ui| {
                                                    let avatar = Avatar::Initials {
                                                        initials: account.initials.clone(),
                                                        hue: account.hue,
                                                    };
                                                    draw_avatar(
                                                        ui,
                                                        &avatar,
                                                        34.0,
                                                        if active {
                                                            p.accent_soft
                                                        } else {
                                                            p.paper
                                                        },
                                                        p,
                                                    );
                                                    ui.column().w_fill().gap(2.0).children(|ui| {
                                                        ui.row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(6.0)
                                                            .children(|ui| {
                                                                ui.text(account.name.get(lang))
                                                                    .text_size(13.0)
                                                                    .font_weight(
                                                                        FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(p.ink)
                                                                    .truncate();
                                                                if active {
                                                                    ui.container(
                                                                        Style::row()
                                                                            .h(19.0)
                                                                            .px(6.0)
                                                                            .items_center()
                                                                            .gap(3.0)
                                                                            .bg(p.accent)
                                                                            .rounded(99.0),
                                                                    )
                                                                    .children(|ui| {
                                                                        ui.icon(IconName::Check)
                                                                            .size(10.0)
                                                                            .text_color(
                                                                                p.on_accent,
                                                                            );
                                                                        ui.text(t(
                                                                            lang,
                                                                            "active_account",
                                                                        ))
                                                                        .text_size(9.0)
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(p.on_accent);
                                                                    });
                                                                }
                                                                if account.demo {
                                                                    ui.text(t(
                                                                        lang,
                                                                        "demo_account",
                                                                    ))
                                                                    .text_size(9.5)
                                                                    .text_color(p.faint);
                                                                }
                                                            });
                                                        ui.row()
                                                            .w_fill()
                                                            .items_center()
                                                            .gap(5.0)
                                                            .children(|ui| {
                                                                ui.container(
                                                                    Style::row()
                                                                        .size(7.0, 7.0)
                                                                        .rounded(3.5)
                                                                        .bg(status_color),
                                                                );
                                                                ui.text(t(lang, status_key))
                                                                    .text_size(10.5)
                                                                    .text_color(status_color);
                                                                ui.text(format!(
                                                                    "· {} {}",
                                                                    account.chats.len(),
                                                                    t(
                                                                        lang,
                                                                        "account_conversations"
                                                                    )
                                                                ))
                                                                .text_size(10.5)
                                                                .text_color(p.muted)
                                                                .truncate();
                                                                if unread > 0 {
                                                                    ui.text(format!(
                                                                        "· {} {}",
                                                                        unread,
                                                                        t(lang, "account_unread")
                                                                    ))
                                                                    .text_size(10.5)
                                                                    .text_color(p.accent_strong)
                                                                    .truncate();
                                                                }
                                                            });
                                                    });
                                                    ui.row().gap(2.0).items_center().children(
                                                        |ui| {
                                                            if !active
                                                                && ui
                                                                    .button(t(
                                                                        lang,
                                                                        "switch_account",
                                                                    ))
                                                                    .outline()
                                                                    .small()
                                                                    .clicked()
                                                            {
                                                                switch_to = Some(idx);
                                                            }
                                                            if !account.demo
                                                                && ui
                                                                    .button(t(lang, "sync_now"))
                                                                    .ghost()
                                                                    .small()
                                                                    .clicked()
                                                            {
                                                                sync_account =
                                                                    Some(account.id.clone());
                                                            }
                                                            if !account.demo
                                                                && ui
                                                                    .button(t(
                                                                        lang,
                                                                        "remove_account",
                                                                    ))
                                                                    .ghost()
                                                                    .small()
                                                                    .clicked()
                                                            {
                                                                ask_confirm = Some(
                                                                    ConfirmAction::RemoveAccount {
                                                                        index: idx,
                                                                        account_id: account
                                                                            .id
                                                                            .clone(),
                                                                    },
                                                                );
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                            let info = if account.demo {
                                                t(lang, "demo_account").to_string()
                                            } else {
                                                match account.real.as_ref() {
                                                    Some(real) => {
                                                        format!(
                                                            "{} · {}",
                                                            real.user_id, real.endpoint
                                                        )
                                                    }
                                                    None => String::new(),
                                                }
                                            };
                                            if !info.is_empty() {
                                                ui.text(info)
                                                    .text_size(10.0)
                                                    .text_color(p.muted)
                                                    .truncate();
                                            }
                                        });
                                    }
                                });
                            }
                            if settings_tab == SettingsTab::Contacts {
                                section_heading(ui, t(lang, "contacts"), p);
                                ui.text(t(lang, "contacts_hint"))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                    if self.state.active_account().real.is_some() {
                                        if ui
                                            .button(t(lang, "add_contact"))
                                            .outline()
                                            .small()
                                            .icon(IconName::UserPlus)
                                            .clicked()
                                        {
                                            open_contacts = true;
                                        }
                                    } else {
                                        ui.text(t(lang, "group_real_only"))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                    }
                                });
                            }
                            if settings_tab == SettingsTab::Tags {
                                section_heading(ui, t(lang, "tag_management"), p);
                                ui.text(t(lang, "tag_management_hint"))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                                if tag_rows.is_empty() {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .p(10.0)
                                            .bg(p.paper)
                                            .border(1.0, p.line)
                                            .rounded(10.0),
                                    )
                                    .children(|ui| {
                                        ui.text(t(lang, "no_tags_yet"))
                                            .text_size(11.0)
                                            .text_color(p.muted);
                                    });
                                } else {
                                    ui.column().w_fill().gap(5.0).children(|ui| {
                                        for (key, tag, count, unread) in &tag_rows {
                                            if editing_tag.as_deref() == Some(key.as_str()) {
                                                ui.container(
                                                    Style::column()
                                                        .w_fill()
                                                        .p(10.0)
                                                        .gap(4.0)
                                                        .bg(p.paper)
                                                        .border(1.0, p.accent)
                                                        .rounded(10.0),
                                                )
                                                .children(|ui| {
                                                    let resp = ui
                                                        .text_input(&mut tag_edit_input)
                                                        .small()
                                                        .w_fill()
                                                        .autofocus()
                                                        .response();
                                                    if resp.submitted() || resp.lost_focus() {
                                                        tag_edit_finished = Some((
                                                            key.clone(),
                                                            tag_edit_input.trim().to_string(),
                                                        ));
                                                    }
                                                    ui.text(t(lang, "edit_save_hint"))
                                                        .text_size(9.5)
                                                        .text_color(p.faint);
                                                });
                                            } else {
                                                ui.container(
                                                    Style::row()
                                                        .w_fill()
                                                        .p(9.0)
                                                        .gap(8.0)
                                                        .items_center()
                                                        .bg(p.paper)
                                                        .border(1.0, p.line)
                                                        .rounded(10.0),
                                                )
                                                .children(|ui| {
                                                    ui.container(
                                                        Style::row()
                                                            .h(23.0)
                                                            .px(8.0)
                                                            .items_center()
                                                            .bg(p.accent_soft)
                                                            .rounded(7.0),
                                                    )
                                                    .children(|ui| {
                                                        ui.text(tag.get(lang))
                                                            .text_size(11.5)
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.accent_strong);
                                                    });
                                                    ui.text(format!(
                                                        "{} {} · {} {}",
                                                        count,
                                                        pick(lang, "会话", "chats"),
                                                        unread,
                                                        pick(lang, "未读", "unread")
                                                    ))
                                                    .text_size(10.5)
                                                    .text_color(p.muted)
                                                    .w_fill()
                                                    .truncate();
                                                    if ui
                                                        .button(t(lang, "rename"))
                                                        .ghost()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        rename_clicked = Some(key.clone());
                                                    }
                                                    if ui
                                                        .button(t(lang, "delete"))
                                                        .ghost()
                                                        .small()
                                                        .clicked()
                                                    {
                                                        ask_confirm =
                                                            Some(ConfirmAction::DeleteTag {
                                                                tag: key.clone(),
                                                            });
                                                    }
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                            ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                            ui.text(&settings_about_line)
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
                });
            });

        if let Some(path) = download_dir_to_load {
            if path.is_dir() {
                download_dir = path.to_string_lossy().to_string();
            }
        }
        if let Some(path) = sound_to_load {
            if crate::audio::validate_wav(&path).is_ok() {
                notify_sound_path = path.to_string_lossy().to_string();
            } else {
                self.toast_later(t(lang, "sound_invalid"), IconName::Info);
            }
        }
        if choose_download_folder {
            let current = platform::resolve_download_dir(&download_dir);
            let _ = std::fs::create_dir_all(&current);
            ui.show_file_dialog(
                "download-folder",
                FileDialog::open_folder()
                    .title(t(lang, "choose_folder"))
                    .directory(current),
            );
        }
        if reset_download_folder {
            download_dir.clear();
        }
        if choose_sound {
            let mut dialog = FileDialog::open_file()
                .title(t(lang, "sound_choose"))
                .filter("WAV", &["wav"]);
            if !notify_sound_path.trim().is_empty() {
                if let Some(parent) = std::path::Path::new(&notify_sound_path).parent() {
                    dialog = dialog.directory(parent);
                }
            }
            ui.show_file_dialog("sound-file", dialog);
        }
        if reset_sound {
            notify_sound_path.clear();
        }
        if preview_sound {
            let kind = notify_sound_kind.clone();
            let custom = notify_sound_path.clone();
            if !custom.trim().is_empty()
                && crate::audio::validate_wav(std::path::Path::new(&custom)).is_err()
            {
                self.toast_later(t(lang, "sound_invalid"), IconName::Info);
            } else {
                let _ = std::thread::Builder::new()
                    .name("restsend-sound-preview".into())
                    .spawn(move || {
                        if let Err(error) = crate::audio::play_notification_sound(&kind, &custom) {
                            eprintln!("restsend-desktop: sound preview failed: {error}");
                        }
                    });
            }
        }
        if open_download_folder {
            let dir = platform::resolve_download_dir(&download_dir);
            if let Err(error) = std::fs::create_dir_all(&dir) {
                self.toast_later(
                    format!("{}: {error}", t(lang, "open_folder")),
                    IconName::Info,
                );
            } else {
                open_path_external(ui, &dir);
            }
        }
        if check_update_clicked {
            let url = bootstrap::load().update_url().to_string();
            if url.is_empty() {
                self.toast_later(t(lang, "update_not_configured"), IconName::Info);
            } else {
                self.ui.update_checking = true;
                self.ui.update_error = None;
                self.ui.update_uptodate = false;
                if let Some(service) = &self.service {
                    service.check_update(&url, true);
                }
            }
        }
        if download_update_clicked {
            if let Some((info, _)) = self.ui.update_available.clone() {
                self.ui.update_downloading = true;
                self.ui.update_error = None;
                if let Some(service) = &self.service {
                    service.download_update(info);
                }
            }
        }
        if open_update_file {
            if let Some(pending) = &self.ui.update_downloaded {
                open_path_external(ui, std::path::Path::new(&pending.path));
            }
        }
        if open_update_folder {
            let dir = update::downloads_dir();
            let _ = std::fs::create_dir_all(&dir);
            open_path_external(ui, &dir);
        }
        if telemetry_test_clicked {
            if telemetry::record_manual_test() {
                self.toast_later(t(lang, "telemetry_queued"), IconName::Check);
            } else {
                self.toast_later(t(lang, "telemetry_disabled"), IconName::Info);
            }
        }
        if open_help_requested {
            if let Some(url) = bootstrap::load().help_url() {
                open_url_external(ui, url);
            }
        }
        let mut settings_changed = false;
        if self.download_dir != download_dir {
            self.download_dir = download_dir;
            settings_changed = true;
            self.toast_later(t(lang, "directory_changed"), IconName::Check);
        }
        if self.notify_sound != notify_sound {
            self.notify_sound = notify_sound;
            settings_changed = true;
        }
        if self.notify_sound_kind != notify_sound_kind {
            self.notify_sound_kind = notify_sound_kind;
            settings_changed = true;
        }
        if self.notify_sound_path != notify_sound_path {
            self.notify_sound_path = notify_sound_path;
            settings_changed = true;
        }
        if self.telemetry_enabled != telemetry_enabled {
            self.telemetry_enabled = telemetry_enabled;
            telemetry::update_enabled(telemetry_enabled);
            settings_changed = true;
            telemetry::record(
                "telemetry_toggled",
                serde_json::json!({"enabled": telemetry_enabled}),
            );
        }
        if self.update_auto_check != update_auto_check {
            self.update_auto_check = update_auto_check;
            settings_changed = true;
            if update_auto_check {
                let url = bootstrap::load().update_url().to_string();
                if !url.is_empty() && !self.ui.update_checking && !self.ui.update_downloading {
                    self.ui.update_checking = true;
                    self.ui.update_error = None;
                    if let Some(service) = &self.service {
                        service.check_update(&url, false);
                    }
                }
            }
        }
        if settings_changed {
            self.persist();
        }
        self.ui.settings_tab = settings_tab;
        self.ui.profile_name_input = profile_name_input;
        if save_profile_name {
            if let Some(service) = &self.service {
                service.update_profile(
                    &active_account.id,
                    Some(self.ui.profile_name_input.trim().to_string()),
                    None,
                );
                self.ui.profile_updating = true;
            }
        }
        if let Some(path) = avatar_to_load {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(bitmap) = decode_bitmap(&bytes) {
                    self.ui
                        .avatar_preview
                        .insert(active_account.id.clone(), bitmap);
                }
            }
            if let Some(service) = &self.service {
                service.update_profile(&active_account.id, None, Some(path));
                self.ui.profile_updating = true;
            }
        }
        if choose_avatar {
            ui.show_file_dialog(
                "avatar-file",
                FileDialog::open_file().title(t(lang, "set_avatar")),
            );
        }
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
        if let Some(path) = bg_to_load {
            match std::fs::read(&path)
                .ok()
                .and_then(|bytes| decode_bitmap(&bytes).ok())
            {
                Some(bitmap) => {
                    self.chat_background_path = path.to_string_lossy().to_string();
                    self.chat_bg_source = Some(bitmap.clone());
                    self.chat_bg_cover = Some(bitmap);
                    self.chat_bg_cover_size = (0, 0);
                    self.persist();
                }
                None => {
                    self.pending_toasts
                        .push((t(lang, "background_failed").to_string(), IconName::Info));
                }
            }
        }
        if choose_background {
            ui.show_file_dialog(
                "chat-bg",
                FileDialog::open_file().title(t(lang, "choose_image")),
            );
        }
        self.ui.settings_tag_input = tag_edit_input;
        if let Some(key) = rename_clicked {
            self.ui.settings_tag_edit = Some(key.clone());
            self.ui.settings_tag_input = key;
        }
        if let Some((old, new)) = tag_edit_finished {
            if !new.is_empty() && new != old {
                self.rename_tag_across_chats(&old, &new);
                ui.toast(t(lang, "tag_renamed"));
            }
            self.ui.settings_tag_edit = None;
            self.ui.settings_tag_input.clear();
        }
        if open_contacts {
            self.ui.settings_open = false;
            self.ui.contacts_open = true;
            self.ui.profile_mode = false;
            self.ui.contact_busy = false;
            self.ui.contact_result = None;
            self.ui.contact_error = None;
        }
        if let Some(index) = switch_to {
            self.switch_account_ui(index);
        }
        if let Some(account_id) = sync_account {
            if let Some(service) = &self.service {
                service.sync_now(&account_id);
            }
            ui.toast(t(lang, "syncing"));
        }
        if close {
            self.ui.settings_open = false;
            self.ui.confirm = None;
            self.ui.settings_tag_edit = None;
            self.ui.settings_tag_input.clear();
        }
        if let Some(action) = ask_confirm {
            self.ui.confirm = Some(action);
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
        let sso_waiting = self.ui.sso_waiting;
        let mut sso_clicked = false;
        let mut submit = false;
        let mut set_theme: Option<ThemeMode> = None;
        let mut set_lang: Option<Lang> = None;
        let left_w = (w * 0.42).clamp(360.0, 560.0);
        let boot = bootstrap::load();
        let brand = boot.brand_title();
        let oem_custom = !boot
            .oem_name()
            .eq_ignore_ascii_case(bootstrap::DEFAULT_OEM_NAME);
        let tagline = boot
            .welcome_tagline
            .clone()
            .unwrap_or_else(|| t(lang, "welcome_tagline").to_string());
        let custom_icon = boot
            .oem_icon_bytes()
            .and_then(|bytes| Bitmap::from_png(&bytes).ok());
        let welcome_title = if oem_custom {
            match lang {
                Lang::Zh => format!("登录到 {}", boot.oem_name()),
                Lang::En => format!("Sign in to {}", boot.oem_name()),
            }
        } else {
            t(lang, "welcome_title").to_string()
        };
        let welcome_note = if oem_custom {
            match lang {
                Lang::Zh => format!(
                    "使用任意 {} 服务，登录后会话会同步到本机。",
                    boot.oem_name()
                ),
                Lang::En => format!(
                    "Use any {} server. Chats sync locally after sign-in.",
                    boot.oem_name()
                ),
            }
        } else {
            t(lang, "welcome_note").to_string()
        };
        let welcome_point_real = if oem_custom {
            match lang {
                Lang::Zh => format!("直接连接真实 {} 服务", boot.oem_name()),
                Lang::En => format!("Connects straight to a real {} server", boot.oem_name()),
            }
        } else {
            t(lang, "welcome_point_real").to_string()
        };
        let about_line = boot
            .product_note
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if oem_custom {
                    match lang {
                        Lang::Zh => format!("{} · 原生客户端", boot.oem_name()),
                        Lang::En => format!("{} · native client", boot.oem_name()),
                    }
                } else {
                    t(lang, "about").to_string()
                }
            });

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
                            if let Some(bitmap) = &custom_icon {
                                ui.image(bitmap).size(28.0, 28.0);
                            } else {
                                ui.icon(IconName::Sparkle).size(24.0).text_color(p.rail_ink);
                            }
                        });
                        ui.text(&brand)
                            .text_size(30.0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.rail_ink);
                        ui.text(&tagline)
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
                            let label = if key == "welcome_point_real" {
                                welcome_point_real.as_str()
                            } else {
                                t(lang, key)
                            };
                            ui.row().gap(9.0).items_center().children(|ui| {
                                ui.icon(IconName::Check)
                                    .size(15.0)
                                    .text_color(p.rail_ink.alpha(0.85));
                                ui.text(label)
                                    .text_size(12.5)
                                    .text_color(p.rail_ink.alpha(0.76));
                            });
                        }
                    });
                    ui.text(&about_line)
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
                                ui.text(&welcome_title)
                                    .text_size(19.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                            });
                            ui.text(&welcome_note).text_size(11.5).text_color(p.muted);
                            form_field(ui, t(lang, "server_url"), &mut form.endpoint, false, p);
                            form_field(ui, t(lang, "email"), &mut form.email, false, p);
                            form_field(ui, t(lang, "password"), &mut form.password, true, p);
                            form_field(ui, t(lang, "token_optional"), &mut form.token, true, p);
                            if boot.oauth_config().is_some() {
                                ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                    ui.text(t(lang, "sso_or"))
                                        .text_size(10.5)
                                        .text_color(p.faint);
                                    ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                });
                                ui.row().w_fill().justify_center().children(|ui| {
                                    if ui
                                        .button(if sso_waiting {
                                            t(lang, "sso_reopen")
                                        } else {
                                            t(lang, "sso_sign_in")
                                        })
                                        .outline()
                                        .icon(IconName::Shield)
                                        .disabled(busy || form.endpoint.trim().is_empty())
                                        .clicked()
                                    {
                                        sso_clicked = true;
                                    }
                                });
                                if sso_waiting {
                                    ui.text(t(lang, "sso_waiting_hint"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                }
                            }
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
        if sso_clicked && !busy {
            let endpoint = self.ui.login_form.endpoint.trim().to_string();
            self.start_sso_login(ui, &endpoint);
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
        let sso_waiting = self.ui.sso_waiting;
        let boot = bootstrap::load();
        let mut sso_clicked = false;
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
                    if boot.oauth_config().is_some() {
                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                            ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                            ui.text(t(lang, "sso_or"))
                                .text_size(10.0)
                                .text_color(p.faint);
                            ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                        });
                        ui.row().w_fill().justify_center().children(|ui| {
                            if ui
                                .button(if sso_waiting {
                                    t(lang, "sso_reopen")
                                } else {
                                    t(lang, "sso_sign_in")
                                })
                                .outline()
                                .small()
                                .icon(IconName::Shield)
                                .disabled(busy || form.endpoint.trim().is_empty())
                                .clicked()
                            {
                                sso_clicked = true;
                            }
                        });
                        if sso_waiting {
                            ui.text(t(lang, "sso_waiting_hint"))
                                .text_size(10.0)
                                .text_color(p.muted);
                        }
                    }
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
        if sso_clicked && !busy {
            let endpoint = self.ui.login_form.endpoint.trim().to_string();
            self.start_sso_login(ui, &endpoint);
        }
        if submit && !busy {
            self.ui.login_busy = true;
            self.ui.login_error = None;
            self.begin_login(ui);
        }
    }

    fn participant_options(&self) -> Vec<(String, String)> {
        let lang = self.state.lang;
        let me = self
            .state
            .active_account()
            .real
            .as_ref()
            .map(|r| r.user_id.clone())
            .unwrap_or_default();
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        if let Some(account) = self.state.accounts.get(self.state.active_account) {
            for chat in &account.chats {
                match chat.kind {
                    ChatKind::Direct => {
                        if let Some((a, b)) = chat.topic_id.split_once(':') {
                            let peer = if a == me {
                                Some(b)
                            } else if b == me {
                                Some(a)
                            } else {
                                None
                            };
                            if let Some(peer) = peer.filter(|p| !p.is_empty() && *p != me) {
                                map.entry(peer.to_string())
                                    .or_insert_with(|| chat.display_name(lang).to_string());
                            }
                        }
                    }
                    ChatKind::Group | ChatKind::Agent => {
                        if let Some(members) = self.ui.member_lists.get(&chat.topic_id) {
                            for member in members {
                                if !member.user_id.is_empty() && member.user_id != me {
                                    map.entry(member.user_id.clone())
                                        .or_insert_with(|| member.name.get(lang).to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        for account in &self.state.accounts {
            if let Some(real) = &account.real {
                if !real.user_id.is_empty() && real.user_id != me {
                    map.entry(real.user_id.clone())
                        .or_insert_with(|| account.name.get(lang).to_string());
                }
            }
        }
        if let Some(user) = &self.ui.contact_result {
            if !user.user_id.is_empty() && user.user_id != me {
                map.entry(user.user_id.clone()).or_insert_with(|| {
                    if user.name.trim().is_empty() || user.name == user.user_id {
                        user.user_id.clone()
                    } else {
                        user.name.clone()
                    }
                });
            }
        }
        for id in &self.ui.group_members {
            let id = id.trim();
            if !id.is_empty() && id != me {
                map.entry(id.to_string()).or_insert_with(|| id.to_string());
            }
        }
        map.into_iter()
            .map(|(id, name)| {
                let label = if name == id {
                    id.clone()
                } else {
                    format!("{name} · {id}")
                };
                (id, label)
            })
            .collect()
    }

    /// Create-group dialog for real accounts with a searchable participant picker.
    fn group_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut name = self.ui.group_name.clone();
        let mut members = self.ui.group_members.clone();
        let mut created_member: Option<String> = None;
        let options = self.participant_options();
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
                    ui.column().w_fill().gap(4.0).children(|ui| {
                        ui.text(t(lang, "group_participants"))
                            .text_size(11.0)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.ink2);
                        ui.multi_combobox(&mut members, &options)
                            .placeholder(t(lang, "group_participants_placeholder"))
                            .creatable(&mut created_member)
                            .w_fill()
                            .small();
                        ui.text(t(lang, "group_participants_hint"))
                            .text_size(10.0)
                            .text_color(p.muted);
                    });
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
        if let Some(id) = created_member {
            let id = id.trim().to_string();
            if !id.is_empty() && !members.contains(&id) {
                members.push(id);
            }
        }
        self.ui.group_name = name;
        self.ui.group_members = members;
        if close {
            self.ui.group_open = false;
            self.ui.group_error = None;
        }
        if submit {
            let account_id = self.state.active_account().id.clone();
            let me = self
                .state
                .active_account()
                .real
                .as_ref()
                .map(|r| r.user_id.clone())
                .unwrap_or_default();
            let is_real = self.state.active_account().real.is_some();
            let mut member_list = Vec::new();
            if !me.is_empty() {
                member_list.push(me.clone());
            }
            for id in &self.ui.group_members {
                let id = id.trim();
                if !id.is_empty() && id != me && !member_list.iter().any(|existing| existing == id)
                {
                    member_list.push(id.to_string());
                }
            }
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
    fn cover_bitmap_crops_center_without_stretching() {
        // 4x1: red, green, blue, white.
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let source = Bitmap::from_rgba(4, 1, rgba).unwrap();
        let covered = cover_bitmap(&source, 2, 1);
        assert_eq!(covered.size(), (2, 1));
        let out = covered.rgba();
        // Central two pixels of a 2:1 target crop keep green and blue.
        assert_eq!(&out[0..4], &[0, 255, 0, 255]);
        assert_eq!(&out[4..8], &[0, 0, 255, 255]);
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
