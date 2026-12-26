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
use crate::preview::{PreviewAction, PreviewState};
use crate::telemetry;
use crate::theme::{cpui_theme, Palette};
use crate::update::{self, PendingUpdate, UpdateCheckOutcome, UpdateInfo};
use crate::urlhandler::{self, UrlAction};
use chat_view::{
    chat_search_key, link_scan_key, refresh_chat_view, ChatSearchCache, ChatViewSnapshot,
    LinkScanCache,
};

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
    list_tab: ListTab,
    contact_search: String,
    contacts_loading: bool,
    contacts_error: Option<String>,
    contact_edit: Option<ContactEditState>,
    contact_edit_busy: bool,
    contact_edit_error: Option<String>,
    contact_reason: String,
    contact_pending: bool,
    contact_privacy_open: bool,
    contact_privacy_allow: bool,
    contact_privacy_approval: bool,
    contact_privacy_busy: bool,
    contact_privacy_error: Option<String>,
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
    source_input: String,
    source_editing: bool,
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
    media_scan: Option<(String, String, usize, u64)>,
    chat_view: ChatViewSnapshot,
    chat_search_cache: Option<ChatSearchCache>,
    link_scan: Option<LinkScanCache>,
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
    preview: PreviewState,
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
enum ListTab {
    Chats,
    Contacts,
}

#[derive(Clone, Debug)]
struct ContactEditState {
    user_id: String,
    name: String,
    remark: String,
    source: String,
    is_star: bool,
    is_blocked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContactMenuAction {
    Edit,
    ToggleStar,
    ToggleBlock,
    Remove,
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
            list_tab: ListTab::Chats,
            contact_search: String::new(),
            contacts_loading: false,
            contacts_error: None,
            contact_edit: None,
            contact_edit_busy: false,
            contact_edit_error: None,
            contact_reason: String::new(),
            contact_pending: false,
            contact_privacy_open: false,
            contact_privacy_allow: true,
            contact_privacy_approval: true,
            contact_privacy_busy: false,
            contact_privacy_error: None,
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
            source_input: String::new(),
            source_editing: false,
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
            chat_view: ChatViewSnapshot::default(),
            chat_search_cache: None,
            link_scan: None,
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
            preview: PreviewState::default(),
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
    Preview(PreviewAction),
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
    SaveSource(String),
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

mod actions;
mod chat;
mod chat_list;
mod chat_view;
mod contacts;
mod context;
mod events;
mod modal_confirm;
mod modal_contact;
mod modal_group;
mod modal_join;
mod modal_login;
mod modal_settings;
mod modal_welcome;
mod preview_host;
mod rail;
mod sidebar;
#[cfg(test)]
mod tests;
mod timeline;
mod util;
mod widgets;

use self::context::*;
use self::timeline::*;
use self::util::*;
use self::widgets::*;

pub use self::util::main_window_options;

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
        let had_events = !events.is_empty();
        for event in events {
            self.handle_backend_event(event);
        }
        if had_events {
            self.state.touch_all_chat_views();
        }
    }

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
            } else if self.ui.remark_editing
                || self.ui.source_editing
                || self.ui.tag_editing
            {
                self.ui.remark_editing = false;
                self.ui.source_editing = false;
                self.ui.tag_editing = false;
            } else if self.ui.join_open && !self.ui.join_busy {
                self.ui.join_open = false;
                self.ui.join_error = None;
            } else if self.ui.contact_privacy_open && !self.ui.contact_privacy_busy {
                self.ui.contact_privacy_open = false;
                self.ui.contact_privacy_error = None;
            } else if self.ui.contact_edit.is_some() && !self.ui.contact_edit_busy {
                self.ui.contact_edit = None;
                self.ui.contact_edit_error = None;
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

        if self.ui.list_tab == ListTab::Contacts {
            self.ensure_contacts_loaded();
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

        // Derived chat list/search views are rebuilt only when the account's
        // revision or filter state changes, never once per frame.
        refresh_chat_view(&mut self.ui.chat_view, &self.state);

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
                let collapse = if self.ui.list_tab == ListTab::Contacts {
                    self.contacts_list_pane(ui, &p, list_w, compact)
                } else {
                    self.chat_list_pane(ui, &p, list_w, compact)
                };
                if collapse {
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
            refresh_chat_view(&mut self.ui.chat_view, &self.state);
            self.chat_pane(ui, &p, chat_w, compact);
            if panel_visible {
                refresh_chat_view(&mut self.ui.chat_view, &self.state);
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
        if self.ui.contact_edit.is_some() {
            self.contact_edit_modal(ui, &p);
        }
        if self.ui.contact_privacy_open {
            self.contact_privacy_modal(ui, &p);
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
        if self.ui.preview.image.is_open() {
            self.image_viewer_overlay(ui, &p);
        }

        if self.ui.voice.playing.is_some() || self.recorder.is_some() {
            ui.request_repaint_after(Duration::from_millis(60));
        } else if !self.ui.typing.is_empty() {
            ui.request_repaint_after(Duration::from_millis(500));
        }
    }
}
