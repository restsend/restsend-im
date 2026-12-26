//! RestSend service bridge.
//!
//! A single Tokio runtime hosts one `restsend::Client` per real account. CPUI's
//! main thread sends [`Command`]s and drains [`BackendEvent`]s; core callbacks
//! only enqueue events and wake the UI through CPUI's [`Waker`].
//!
//! Demo accounts never enter this module — they are pure UI fixtures.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender as MpscSender};
use std::sync::Arc;

use cpui::Waker;
use restsend_sdk::callback::{
    ChatRequestStatus, DownloadCallback, MessageCallback, RsCallback, SyncChatLogsCallback,
    SyncConversationsCallback, UploadCallback,
};
use restsend_sdk::client::Client;
use restsend_sdk::models::conversation::Tag;
use restsend_sdk::models::{
    AuthInfo, ChatLog, ChatLogStatus, Contact as SdkContact, ContactRequest as SdkContactRequest,
    ContactSettingsUpdateForm, ContactUpdateForm, Content, Conversation, GetChatLogsResult,
    LinkPreview,
};
use restsend_sdk::request::ChatRequest;
use restsend_sdk::services::auth;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::bootstrap;
use crate::build_info;
use crate::i18n::Lang;
use crate::model::*;
use crate::oauth;
use crate::platform;
use crate::update::{self, PendingUpdate, UpdateCheckOutcome, UpdateInfo};

#[derive(Clone, Debug)]
pub struct GroupKnockView {
    pub user_id: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct TopicSummary {
    pub name: String,
    pub members: u32,
}

#[derive(Clone, Debug)]
pub struct NoticeView {
    pub text: String,
    pub publisher: String,
    pub updated_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupSettingsView {
    pub require_approval: bool,
    pub allow_join: bool,
    pub searchable: bool,
}

#[derive(Clone, Debug)]
pub struct UserView {
    pub user_id: String,
    pub name: String,
    pub remark: String,
    pub is_contact: bool,
}

/// Events delivered to the UI thread. Keep these small and self-contained.
#[derive(Debug)]
pub enum BackendEvent {
    LoginSucceeded {
        auth: AuthInfo,
    },
    LoginFailed {
        message: String,
    },
    AccountStatus {
        account_id: String,
        status: AccountStatus,
        reason: Option<String>,
    },
    Conversations {
        account_id: String,
        chats: Vec<Chat>,
    },
    GroupCreated {
        account_id: String,
        chat: Chat,
    },
    TopicInfo {
        account_id: String,
        topic_id: String,
        name: String,
        members: u32,
    },
    TopicMembers {
        topic_id: String,
        members: Vec<GroupMember>,
    },
    TopicNotice {
        topic_id: String,
        notice: Option<NoticeView>,
    },
    TopicSettings {
        topic_id: String,
        settings: GroupSettingsView,
    },
    GroupActionDone {
        account_id: String,
        topic_id: String,
        action: String,
        target: Option<String>,
    },
    Logs {
        account_id: String,
        topic_id: String,
        messages: Vec<Message>,
    },
    FileReady {
        account_id: String,
        topic_id: String,
        message_id: String,
        path: PathBuf,
    },
    DownloadFailed {
        message_id: String,
        reason: String,
    },
    Incoming {
        account_id: String,
        topic_id: String,
        message: Message,
        mentioned: bool,
    },
    Reactions {
        account_id: String,
        topic_id: String,
        target_id: String,
        reactions: Vec<Reaction>,
    },
    SendAccepted {
        account_id: String,
        local_id: String,
        chat_id: String,
    },
    SendFailed {
        account_id: String,
        local_id: String,
        reason: String,
    },
    RecallApplied {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    GroupKnocks {
        topic_id: String,
        knocks: Vec<GroupKnockView>,
    },
    TopicLookup {
        topic_id: String,
        info: Option<TopicSummary>,
        error: Option<String>,
    },
    JoinFinished {
        account_id: String,
        topic_id: String,
        ok: bool,
        error: String,
    },
    ChatCleared {
        account_id: String,
        topic_id: String,
    },
    ChatRemoved {
        account_id: String,
        topic_id: String,
    },
    UserLookup {
        user_id: String,
        profile: Option<UserView>,
        error: Option<String>,
    },
    ContactUpdated {
        account_id: String,
        user_id: String,
        contact: Option<Contact>,
        is_contact: bool,
        error: Option<String>,
    },
    ContactsLoaded {
        account_id: String,
        contacts: Vec<Contact>,
        total: u64,
        offset: u64,
        append: bool,
        error: Option<String>,
    },
    ContactRequestsLoaded {
        account_id: String,
        incoming: Vec<ContactRequestView>,
        outgoing: Vec<ContactRequestView>,
        error: Option<String>,
    },
    ContactSettingsLoaded {
        account_id: String,
        settings: ContactPrivacy,
        error: Option<String>,
    },
    ContactAdded {
        account_id: String,
        user_id: String,
        status: String,
        contact: Option<Contact>,
        request: Option<ContactRequestView>,
        error: Option<String>,
    },
    ContactRequestUpdated {
        account_id: String,
        request_id: String,
        request: Option<ContactRequestView>,
        error: Option<String>,
    },
    Typing {
        account_id: String,
        topic_id: String,
        user_id: Option<String>,
    },
    UpdateChecked {
        manual: bool,
        outcome: Option<UpdateCheckOutcome>,
        error: Option<String>,
    },
    UpdateDownloaded {
        pending: PendingUpdate,
    },
    UpdateDownloadFailed {
        version: String,
        error: String,
    },
    DirectChatReady {
        account_id: String,
        user_id: String,
        chat: Chat,
    },
    OAuthToken {
        endpoint: String,
        token: String,
        email: String,
        display_name: Option<String>,
    },
    OAuthFailed {
        error: String,
    },
    BotActionDone {
        message_id: String,
        action_id: String,
        label: String,
        actor: String,
        error: Option<String>,
    },
    ProfileUpdated {
        account_id: String,
        display_name: Option<String>,
        avatar_url: Option<String>,
        error: Option<String>,
    },
    OperationFailed {
        message: String,
    },
    LinkPreview {
        url: String,
        preview: Option<LinkPreview>,
        error: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub enum GroupAction {
    LoadMembers,
    LoadKnocks,
    AcceptKnock(String),
    RejectKnock(String),
    AddMember(String),
    RemoveMember(String),
    AddAdmin(String),
    RemoveAdmin(String),
    TransferOwner(String),
    Leave,
    Dismiss,
}

#[derive(Debug)]
pub enum Command {
    Login {
        endpoint: String,
        email: String,
        password: String,
        token: String,
    },
    Resume {
        auth: AuthInfo,
    },
    OpenChat {
        account_id: String,
        topic_id: String,
    },
    SyncNow {
        account_id: String,
    },
    SendText {
        account_id: String,
        topic_id: String,
        local_id: String,
        text: String,
        reply_id: Option<String>,
    },
    SendImage {
        account_id: String,
        topic_id: String,
        local_id: String,
        path: PathBuf,
        reply_id: Option<String>,
    },
    SendFile {
        account_id: String,
        topic_id: String,
        local_id: String,
        path: PathBuf,
        reply_id: Option<String>,
    },
    DownloadAttachment {
        account_id: String,
        topic_id: String,
        message_id: String,
        url: String,
    },
    SendVoice {
        account_id: String,
        topic_id: String,
        local_id: String,
        path: PathBuf,
        duration_secs: u32,
    },
    Recall {
        account_id: String,
        topic_id: String,
        chat_id: String,
    },
    React {
        account_id: String,
        topic_id: String,
        chat_id: String,
        kind: String,
        add: bool,
    },
    Typing {
        account_id: String,
        topic_id: String,
    },
    CreateGroup {
        account_id: String,
        name: String,
        members: Vec<String>,
    },
    GroupAction {
        account_id: String,
        topic_id: String,
        action: GroupAction,
    },
    SetSticky {
        account_id: String,
        topic_id: String,
        value: bool,
    },
    SetMute {
        account_id: String,
        topic_id: String,
        value: bool,
    },
    SetRemark {
        account_id: String,
        topic_id: String,
        text: Option<String>,
    },
    SetTag {
        account_id: String,
        topic_id: String,
        tag: Option<String>,
    },
    SetSource {
        account_id: String,
        topic_id: String,
        source: String,
    },
    ClearChat {
        account_id: String,
        topic_id: String,
    },
    RemoveChat {
        account_id: String,
        topic_id: String,
    },
    LookupTopic {
        account_id: String,
        topic_id: String,
    },
    JoinTopic {
        account_id: String,
        topic_id: String,
        message: String,
    },
    LookupUser {
        account_id: String,
        user_id: String,
    },
    ListContacts {
        account_id: String,
        offset: u64,
        limit: u32,
        keyword: String,
    },
    UpdateContact {
        account_id: String,
        user_id: String,
        is_contact: Option<bool>,
        is_star: Option<bool>,
        is_blocked: Option<bool>,
        remark: Option<String>,
        source: Option<String>,
    },
    ListContactRequests {
        account_id: String,
    },
    UpdateContactSettings {
        account_id: String,
        allow_add_contact: Option<bool>,
        require_contact_approval: Option<bool>,
    },
    LoadContactSettings {
        account_id: String,
    },
    AddContact {
        account_id: String,
        user_id: String,
        reason: String,
    },
    RespondContactRequest {
        account_id: String,
        request_id: String,
        accept: bool,
    },
    CancelContactRequest {
        account_id: String,
        request_id: String,
    },
    OpenDirectChat {
        account_id: String,
        user_id: String,
    },
    Reconnect {
        account_id: String,
    },
    UpdateTopicSettings {
        account_id: String,
        topic_id: String,
        private: bool,
        knock_need_verify: bool,
        searchable: bool,
    },
    UpdateProfile {
        account_id: String,
        display_name: Option<String>,
        avatar_path: Option<PathBuf>,
    },
    CheckUpdate {
        url: String,
        manual: bool,
    },
    DownloadUpdate {
        info: UpdateInfo,
    },
    OAuthExchange {
        request: oauth::ExchangeRequest,
    },
    BotAction {
        account_id: String,
        topic_id: String,
        message_id: String,
        action_id: String,
        value: Option<String>,
    },
    FetchLinkPreview {
        account_id: String,
        url: String,
    },
    Shutdown,
}

/// Owns the runtime; dropping the app stops the service.
pub struct Backend {
    cmd_tx: UnboundedSender<Command>,
    evt_rx: Receiver<BackendEvent>,
    runtime: Option<Runtime>,
}

impl Backend {
    pub fn start(waker: Waker) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("restsend-service")
            .build()
            .expect("build Tokio runtime");
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (evt_tx, evt_rx) = std::sync::mpsc::channel();
        let handle = runtime.handle().clone();
        runtime.spawn(command_loop(cmd_rx, evt_tx, waker, handle));
        Self {
            cmd_tx,
            evt_rx,
            runtime: Some(runtime),
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.cmd_tx.send(command);
    }

    pub fn try_recv(&self) -> Option<BackendEvent> {
        self.evt_rx.try_recv().ok()
    }

    pub fn login(&self, endpoint: String, email: String, password: String, token: String) {
        self.send(Command::Login {
            endpoint,
            email,
            password,
            token,
        });
    }

    pub fn resume(&self, auth: &AuthInfo) {
        self.send(Command::Resume { auth: auth.clone() });
    }

    pub fn open_chat(&self, account_id: &str, topic_id: &str) {
        self.send(Command::OpenChat {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
        });
    }

    pub fn sync_now(&self, account_id: &str) {
        self.send(Command::SyncNow {
            account_id: account_id.into(),
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_text(
        &self,
        account_id: &str,
        topic_id: &str,
        local_id: &str,
        text: &str,
        reply_id: Option<String>,
    ) {
        self.send(Command::SendText {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            local_id: local_id.into(),
            text: text.into(),
            reply_id,
        });
    }

    pub fn send_image(
        &self,
        account_id: &str,
        topic_id: &str,
        local_id: &str,
        path: PathBuf,
        reply_id: Option<String>,
    ) {
        self.send(Command::SendImage {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            local_id: local_id.into(),
            path,
            reply_id,
        });
    }

    pub fn send_file(
        &self,
        account_id: &str,
        topic_id: &str,
        local_id: &str,
        path: PathBuf,
        reply_id: Option<String>,
    ) {
        self.send(Command::SendFile {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            local_id: local_id.into(),
            path,
            reply_id,
        });
    }

    pub fn download_attachment(
        &self,
        account_id: &str,
        topic_id: &str,
        message_id: &str,
        url: &str,
    ) {
        self.send(Command::DownloadAttachment {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            message_id: message_id.into(),
            url: url.into(),
        });
    }

    pub fn group_action(&self, account_id: &str, topic_id: &str, action: GroupAction) {
        self.send(Command::GroupAction {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            action,
        });
    }

    pub fn send_voice(
        &self,
        account_id: &str,
        topic_id: &str,
        local_id: &str,
        path: PathBuf,
        duration_secs: u32,
    ) {
        self.send(Command::SendVoice {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            local_id: local_id.into(),
            path,
            duration_secs,
        });
    }

    pub fn recall(&self, account_id: &str, topic_id: &str, chat_id: &str) {
        self.send(Command::Recall {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            chat_id: chat_id.into(),
        });
    }

    pub fn react(&self, account_id: &str, topic_id: &str, chat_id: &str, kind: &str, add: bool) {
        self.send(Command::React {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            chat_id: chat_id.into(),
            kind: kind.into(),
            add,
        });
    }

    pub fn typing(&self, account_id: &str, topic_id: &str) {
        self.send(Command::Typing {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
        });
    }

    pub fn create_group(&self, account_id: &str, name: &str, members: Vec<String>) {
        self.send(Command::CreateGroup {
            account_id: account_id.into(),
            name: name.into(),
            members,
        });
    }

    pub fn set_sticky(&self, account_id: &str, topic_id: &str, value: bool) {
        self.send(Command::SetSticky {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            value,
        });
    }

    pub fn set_mute(&self, account_id: &str, topic_id: &str, value: bool) {
        self.send(Command::SetMute {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            value,
        });
    }

    pub fn set_remark(&self, account_id: &str, topic_id: &str, text: Option<String>) {
        self.send(Command::SetRemark {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            text,
        });
    }

    pub fn set_tag(&self, account_id: &str, topic_id: &str, tag: Option<String>) {
        self.send(Command::SetTag {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            tag,
        });
    }

    pub fn set_source(&self, account_id: &str, topic_id: &str, source: String) {
        self.send(Command::SetSource {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            source,
        });
    }

    pub fn clear_chat(&self, account_id: &str, topic_id: &str) {
        self.send(Command::ClearChat {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
        });
    }

    pub fn remove_chat(&self, account_id: &str, topic_id: &str) {
        self.send(Command::RemoveChat {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
        });
    }

    pub fn lookup_topic(&self, account_id: &str, topic_id: &str) {
        self.send(Command::LookupTopic {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
        });
    }

    pub fn join_topic(&self, account_id: &str, topic_id: &str, message: &str) {
        self.send(Command::JoinTopic {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            message: message.into(),
        });
    }

    pub fn lookup_user(&self, account_id: &str, user_id: &str) {
        self.send(Command::LookupUser {
            account_id: account_id.into(),
            user_id: user_id.into(),
        });
    }

    pub fn list_contacts(&self, account_id: &str, offset: u64, limit: u32, keyword: &str) {
        self.send(Command::ListContacts {
            account_id: account_id.into(),
            offset,
            limit,
            keyword: keyword.into(),
        });
    }

    pub fn update_contact(
        &self,
        account_id: &str,
        user_id: &str,
        is_contact: Option<bool>,
        is_star: Option<bool>,
        is_blocked: Option<bool>,
        remark: Option<String>,
        source: Option<String>,
    ) {
        self.send(Command::UpdateContact {
            account_id: account_id.into(),
            user_id: user_id.into(),
            is_contact,
            is_star,
            is_blocked,
            remark,
            source,
        });
    }

    pub fn set_contact(&self, account_id: &str, user_id: &str, contact: bool) {
        self.update_contact(
            account_id,
            user_id,
            Some(contact),
            None,
            None,
            None,
            None,
        );
    }

    pub fn list_contact_requests(&self, account_id: &str) {
        self.send(Command::ListContactRequests {
            account_id: account_id.into(),
        });
    }

    pub fn update_contact_settings(
        &self,
        account_id: &str,
        allow_add_contact: Option<bool>,
        require_contact_approval: Option<bool>,
    ) {
        self.send(Command::UpdateContactSettings {
            account_id: account_id.into(),
            allow_add_contact,
            require_contact_approval,
        });
    }

    pub fn load_contact_settings(&self, account_id: &str) {
        self.send(Command::LoadContactSettings {
            account_id: account_id.into(),
        });
    }

    pub fn add_contact(&self, account_id: &str, user_id: &str, reason: &str) {
        self.send(Command::AddContact {
            account_id: account_id.into(),
            user_id: user_id.into(),
            reason: reason.into(),
        });
    }

    pub fn respond_contact_request(&self, account_id: &str, request_id: &str, accept: bool) {
        self.send(Command::RespondContactRequest {
            account_id: account_id.into(),
            request_id: request_id.into(),
            accept,
        });
    }

    pub fn cancel_contact_request(&self, account_id: &str, request_id: &str) {
        self.send(Command::CancelContactRequest {
            account_id: account_id.into(),
            request_id: request_id.into(),
        });
    }

    pub fn open_direct_chat(&self, account_id: &str, user_id: &str) {
        self.send(Command::OpenDirectChat {
            account_id: account_id.into(),
            user_id: user_id.into(),
        });
    }

    pub fn reconnect(&self, account_id: &str) {
        self.send(Command::Reconnect {
            account_id: account_id.into(),
        });
    }

    pub fn update_topic_settings(
        &self,
        account_id: &str,
        topic_id: &str,
        private: bool,
        knock_need_verify: bool,
        searchable: bool,
    ) {
        self.send(Command::UpdateTopicSettings {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            private,
            knock_need_verify,
            searchable,
        });
    }

    pub fn check_update(&self, url: &str, manual: bool) {
        self.send(Command::CheckUpdate {
            url: url.into(),
            manual,
        });
    }

    pub fn download_update(&self, info: UpdateInfo) {
        self.send(Command::DownloadUpdate { info });
    }

    pub fn oauth_exchange(&self, request: oauth::ExchangeRequest) {
        self.send(Command::OAuthExchange { request });
    }

    pub fn fetch_link_preview(&self, account_id: &str, url: &str) {
        self.send(Command::FetchLinkPreview {
            account_id: account_id.into(),
            url: url.into(),
        });
    }

    pub fn bot_action(
        &self,
        account_id: &str,
        topic_id: &str,
        message_id: &str,
        action_id: &str,
        value: Option<String>,
    ) {
        self.send(Command::BotAction {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
            message_id: message_id.into(),
            action_id: action_id.into(),
            value,
        });
    }

    pub fn update_profile(
        &self,
        account_id: &str,
        display_name: Option<String>,
        avatar_path: Option<PathBuf>,
    ) {
        self.send(Command::UpdateProfile {
            account_id: account_id.into(),
            display_name,
            avatar_path,
        });
    }
}

struct NoopUpload;
impl UploadCallback for NoopUpload {}

fn group_settings_from_topic(topic: &restsend_sdk::models::Topic) -> GroupSettingsView {
    let searchable = !topic
        .extra
        .as_ref()
        .and_then(|extra| extra.get("rs.searchable"))
        .is_some_and(|value| value.eq_ignore_ascii_case("false"));
    GroupSettingsView {
        require_approval: topic.knock_need_verify,
        allow_join: !topic.private,
        searchable,
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(Command::Shutdown);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// Stable identifier shared by the UI account list and the service sessions.
pub fn session_key(endpoint: &str, user_id: &str) -> String {
    let endpoint = endpoint.trim_end_matches('/').to_lowercase();
    format!("{endpoint}|{user_id}")
}

/// Rebuilds the core auth record from a saved real account.
pub fn auth_info_from_real(real: &RealAccount, name: &str, avatar: &str) -> AuthInfo {
    AuthInfo {
        endpoint: real.endpoint.clone(),
        user_id: real.user_id.clone(),
        avatar: avatar.to_string(),
        name: name.to_string(),
        token: real.token.clone(),
        is_staff: false,
        is_cross_domain: false,
        private_extra: None,
    }
}

#[derive(Clone)]
struct Emitter {
    tx: MpscSender<BackendEvent>,
    waker: Waker,
}

impl Emitter {
    fn emit(&self, event: BackendEvent) {
        let _ = self.tx.send(event);
        self.waker.wake();
    }
}

struct Session {
    client: Arc<Client>,
    auth: AuthInfo,
}

async fn command_loop(
    mut cmd_rx: UnboundedReceiver<Command>,
    tx: MpscSender<BackendEvent>,
    waker: Waker,
    handle: tokio::runtime::Handle,
) {
    let emitter = Emitter { tx, waker };
    let mut sessions: HashMap<String, Session> = HashMap::new();

    while let Some(command) = cmd_rx.recv().await {
        match command {
            Command::Shutdown => break,
            Command::Login {
                endpoint,
                email,
                password,
                token,
            } => {
                let endpoint = endpoint.trim().trim_end_matches('/').to_string();
                let email = email.trim().to_string();
                let result = if !token.trim().is_empty() {
                    auth::login_with_token(
                        endpoint.clone(),
                        email.clone(),
                        token.trim().to_string(),
                    )
                    .await
                } else {
                    auth::login_with_password(endpoint.clone(), email.clone(), password).await
                };
                match result {
                    Ok(info) => {
                        emitter.emit(BackendEvent::LoginSucceeded { auth: info.clone() });
                        start_session(&mut sessions, info, &emitter, &handle);
                    }
                    Err(error) => emitter.emit(BackendEvent::LoginFailed {
                        message: error.to_string(),
                    }),
                }
            }
            Command::Resume { auth } => {
                start_session(&mut sessions, auth, &emitter, &handle);
            }
            Command::SyncNow { account_id } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let callback = Box::new(SyncCallback {
                        account_id,
                        emitter: em,
                    });
                    client
                        .sync_conversations(
                            None, None, None, None, 50, false, None, None, None, callback,
                        )
                        .await;
                });
            }
            Command::OpenChat {
                account_id,
                topic_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::OperationFailed {
                        message: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let current_user = session.auth.user_id.clone();
                let account_id = account_id.clone();
                // Cached pages make reopening a conversation instant and work offline;
                // the background sync below then refreshes the window without blocking
                // the command loop (and other sends/opens) on the network.
                if let Ok(cached) = client.list_cached_chat_logs(&topic_id, 60).await {
                    let messages = logs_to_messages(&cached.items, Some(&current_user));
                    if !messages.is_empty() {
                        emitter.emit(BackendEvent::Logs {
                            account_id: account_id.clone(),
                            topic_id: topic_id.clone(),
                            messages,
                        });
                    }
                }
                let sync_client = client.clone();
                let sync_topic = topic_id.clone();
                let sync_account = account_id.clone();
                let sync_user = current_user.clone();
                let sync_emitter = emitter.clone();
                handle.spawn(async move {
                    let callback = Box::new(LogsCallback {
                        account_id: sync_account,
                        topic_id: sync_topic.clone(),
                        current_user: sync_user,
                        emitter: sync_emitter,
                    });
                    let _ = sync_client
                        .sync_chat_logs_quick(
                            sync_topic,
                            None,
                            60,
                            callback,
                            Some(true),
                        )
                        .await;
                });
                let topic_client = client.clone();
                let topic_for_info = topic_id.clone();
                let account_for_info = account_id.clone();
                let em_info = emitter.clone();
                handle.spawn(async move {
                    if let Ok(topic) = topic_client.get_topic(topic_for_info.clone()).await {
                        if !topic.name.trim().is_empty() {
                            em_info.emit(BackendEvent::TopicInfo {
                                account_id: account_for_info.clone(),
                                topic_id: topic_for_info.clone(),
                                name: topic.name.clone(),
                                members: topic.members,
                            });
                        }
                        let settings = group_settings_from_topic(&topic);
                        let notice = topic.notice.clone().and_then(|notice| {
                            if notice.text.trim().is_empty() {
                                None
                            } else {
                                Some(NoticeView {
                                    text: notice.text,
                                    publisher: notice.publisher,
                                    updated_at: format_time(&notice.updated_at),
                                })
                            }
                        });
                        em_info.emit(BackendEvent::TopicNotice {
                            topic_id: topic_for_info.clone(),
                            notice,
                        });
                        em_info.emit(BackendEvent::TopicSettings {
                            topic_id: topic_for_info,
                            settings,
                        });
                    }
                });
                // Mark read after fetching; the server is authoritative for the cursor.
                let client2 = client.clone();
                let topic = topic_id.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    if let Err(error) = client2.do_read(topic).await {
                        let _ = (account, error);
                    }
                    let _ = em;
                });
            }
            Command::SendText {
                account_id,
                topic_id,
                local_id,
                text,
                reply_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::SendFailed {
                        account_id,
                        local_id,
                        reason: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let callback = Box::new(SendCallback {
                        account_id: account.clone(),
                        local_id: local_id.clone(),
                        emitter: em.clone(),
                    });
                    if let Err(error) = client
                        .do_send_text(topic_id, text, None, reply_id, Some(callback))
                        .await
                    {
                        em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        });
                    }
                });
            }
            Command::SendImage {
                account_id,
                topic_id,
                local_id,
                path,
                reply_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::SendFailed {
                        account_id,
                        local_id,
                        reason: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "image".into());
                    let attachment = restsend_sdk::models::Attachment::from_local(
                        &file_name,
                        &path.to_string_lossy(),
                        false,
                    );
                    let callback = Box::new(SendCallback {
                        account_id: account.clone(),
                        local_id: local_id.clone(),
                        emitter: em.clone(),
                    });
                    if let Err(error) = client
                        .do_send_image(topic_id, attachment, None, reply_id, Some(callback))
                        .await
                    {
                        em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        });
                    }
                });
            }
            Command::SendFile {
                account_id,
                topic_id,
                local_id,
                path,
                reply_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::SendFailed {
                        account_id,
                        local_id,
                        reason: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "file".into());
                    let attachment = restsend_sdk::models::Attachment::from_local(
                        &file_name,
                        &path.to_string_lossy(),
                        false,
                    );
                    let callback = Box::new(SendCallback {
                        account_id: account.clone(),
                        local_id: local_id.clone(),
                        emitter: em.clone(),
                    });
                    if let Err(error) = client
                        .do_send_file(topic_id, attachment, None, false, reply_id, Some(callback))
                        .await
                    {
                        em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        });
                    }
                });
            }
            Command::DownloadAttachment {
                account_id,
                topic_id,
                message_id,
                url,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::DownloadFailed {
                        message_id,
                        reason: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let callback = Box::new(DownloadBridge {
                        account_id: account_id.clone(),
                        topic_id: topic_id.clone(),
                        message_id: message_id.clone(),
                        emitter: em.clone(),
                    });
                    if let Err(error) = client.download_file(url, callback).await {
                        em.emit(BackendEvent::DownloadFailed {
                            message_id,
                            reason: error.to_string(),
                        });
                    }
                });
            }
            Command::SendVoice {
                account_id,
                topic_id,
                local_id,
                path,
                duration_secs,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::SendFailed {
                        account_id,
                        local_id,
                        reason: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "voice.wav".into());
                    let attachment = restsend_sdk::models::Attachment::from_local(
                        &file_name,
                        &path.to_string_lossy(),
                        false,
                    );
                    let callback = Box::new(SendCallback {
                        account_id: account.clone(),
                        local_id: local_id.clone(),
                        emitter: em.clone(),
                    });
                    let duration = duration_secs.to_string();
                    if let Err(error) = client
                        .do_send_voice(
                            topic_id,
                            attachment,
                            duration,
                            None,
                            false,
                            None,
                            Some(callback),
                        )
                        .await
                    {
                        em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        });
                    }
                });
            }
            Command::Recall {
                account_id,
                topic_id,
                chat_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let account = account_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client
                        .do_recall(topic_id.clone(), chat_id.clone(), None)
                        .await
                    {
                        Ok(_) => em.emit(BackendEvent::RecallApplied {
                            account_id: account,
                            topic_id,
                            chat_id,
                        }),
                        Err(error) => em.emit(BackendEvent::OperationFailed {
                            message: error.to_string(),
                        }),
                    }
                });
            }
            Command::React {
                account_id,
                topic_id,
                chat_id,
                kind,
                add,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match update_reaction(&client, &topic_id, &chat_id, &kind, add).await {
                        Ok(reactions) => em.emit(BackendEvent::Reactions {
                            account_id,
                            topic_id,
                            target_id: chat_id,
                            reactions,
                        }),
                        Err(error) => em.emit(BackendEvent::OperationFailed {
                            message: error.to_string(),
                        }),
                    }
                });
            }
            Command::Typing {
                account_id,
                topic_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    handle.spawn(async move {
                        let _ = client.do_typing(topic_id).await;
                    });
                }
            }
            Command::CreateGroup {
                account_id,
                name,
                members,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::OperationFailed {
                        message: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client
                        .create_topic(members, Some(name.clone()), None, None)
                        .await
                    {
                        Ok(conversation) => {
                            let mut chat = conversation_to_chat(&conversation);
                            chat.name = L::same(name.clone());
                            chat.kind = ChatKind::Group;
                            chat.avatar = Avatar::Initials {
                                initials: L::same(first_char(&name)),
                                hue: Hue::from_seed(&chat.topic_id),
                            };
                            em.emit(BackendEvent::GroupCreated { account_id, chat });
                        }
                        Err(error) => {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    }
                });
            }
            Command::GroupAction {
                account_id,
                topic_id,
                action,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::OperationFailed {
                        message: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let my_id = session.auth.user_id.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match action {
                        GroupAction::LoadMembers => {
                            let result = load_group_members(&client, &topic_id, &my_id).await;
                            match result {
                                Ok(members) => {
                                    em.emit(BackendEvent::TopicMembers { topic_id, members })
                                }
                                Err(error) => em.emit(BackendEvent::OperationFailed {
                                    message: error.to_string(),
                                }),
                            }
                        }
                        GroupAction::LoadKnocks => {
                            match client.get_topic_knocks(topic_id.clone()).await {
                                Some(list) => {
                                    let knocks = list
                                        .into_iter()
                                        .map(|k| GroupKnockView {
                                            user_id: k.user_id,
                                            message: k.message,
                                        })
                                        .collect();
                                    em.emit(BackendEvent::GroupKnocks { topic_id, knocks });
                                }
                                None => em.emit(BackendEvent::OperationFailed {
                                    message: "could not load join requests".into(),
                                }),
                            }
                        }
                        GroupAction::AcceptKnock(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "accept_knock",
                                Some(user.clone()),
                                client.accept_topic_join(topic_id.clone(), user, None),
                            )
                            .await;
                        }
                        GroupAction::RejectKnock(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "reject_knock",
                                Some(user.clone()),
                                client.decline_topic_join(topic_id.clone(), user, None),
                            )
                            .await;
                        }
                        GroupAction::AddMember(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "add_member",
                                Some(user.clone()),
                                client.add_topic_member(topic_id.clone(), user),
                            )
                            .await;
                        }
                        GroupAction::RemoveMember(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "remove_member",
                                Some(user.clone()),
                                client.remove_topic_member(topic_id.clone(), user),
                            )
                            .await;
                        }
                        GroupAction::AddAdmin(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "admin_add",
                                Some(user.clone()),
                                client.add_topic_admin(topic_id.clone(), user),
                            )
                            .await;
                        }
                        GroupAction::RemoveAdmin(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "admin_remove",
                                Some(user.clone()),
                                client.remove_topic_admin(topic_id.clone(), user),
                            )
                            .await;
                        }
                        GroupAction::TransferOwner(user) => {
                            run_group_action(
                                &em,
                                &account_id,
                                &topic_id,
                                "transfer",
                                Some(user.clone()),
                                client.transfer_topic(topic_id.clone(), user),
                            )
                            .await;
                        }
                        GroupAction::Leave => {
                            run_group_action::<()>(
                                &em,
                                &account_id,
                                &topic_id,
                                "leave",
                                None,
                                async { client.quit_topic(topic_id.clone()).await },
                            )
                            .await;
                        }
                        GroupAction::Dismiss => {
                            run_group_action::<()>(
                                &em,
                                &account_id,
                                &topic_id,
                                "dismiss",
                                None,
                                async { client.dismiss_topic(topic_id.clone()).await },
                            )
                            .await;
                        }
                    }
                });
            }
            Command::SetSticky {
                account_id,
                topic_id,
                value,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        if let Err(error) = client.set_conversation_sticky(topic_id, value).await {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    });
                }
            }
            Command::SetMute {
                account_id,
                topic_id,
                value,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        if let Err(error) = client.set_conversation_mute(topic_id, value).await {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    });
                }
            }
            Command::SetRemark {
                account_id,
                topic_id,
                text,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        if let Err(error) = client.set_conversation_remark(topic_id, text).await {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    });
                }
            }
            Command::SetTag {
                account_id,
                topic_id,
                tag,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        let tags = tag
                            .map(|label| {
                                vec![Tag {
                                    id: label.clone(),
                                    tag_type: "group".into(),
                                    label,
                                }]
                            })
                            .filter(|tags| !tags.is_empty());
                        if let Err(error) = client.set_conversation_tags(topic_id, tags).await {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    });
                }
            }
            Command::SetSource {
                account_id,
                topic_id,
                source,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        if let Err(error) =
                            client.set_conversation_source(topic_id, source).await
                        {
                            em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            });
                        }
                    });
                }
            }
            Command::ClearChat {
                account_id,
                topic_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        match client.clean_messages(topic_id.clone()).await {
                            Ok(()) => {
                                if let Ok(cached) =
                                    client.list_cached_chat_logs(&topic_id, 1000).await
                                {
                                    let ids: Vec<String> =
                                        cached.items.into_iter().map(|log| log.id).collect();
                                    if !ids.is_empty() {
                                        let _ = client
                                            .remove_messages(topic_id.clone(), ids, false)
                                            .await;
                                    }
                                }
                                em.emit(BackendEvent::ChatCleared {
                                    account_id: account_id.clone(),
                                    topic_id: topic_id.clone(),
                                });
                                let callback = Box::new(SyncCallback {
                                    account_id,
                                    emitter: em.clone(),
                                });
                                client
                                    .sync_conversations(
                                        None, None, None, None, 50, false, None, None, None,
                                        callback,
                                    )
                                    .await;
                            }
                            Err(error) => em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            }),
                        }
                    });
                }
            }
            Command::RemoveChat {
                account_id,
                topic_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    handle.spawn(async move {
                        client.remove_conversation(topic_id).await;
                    });
                }
            }
            Command::LookupTopic {
                account_id,
                topic_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        match client.get_topic(topic_id.clone()).await {
                            Ok(topic) => em.emit(BackendEvent::TopicLookup {
                                topic_id,
                                info: Some(TopicSummary {
                                    name: if topic.name.trim().is_empty() {
                                        format!(
                                            "Group · {}",
                                            topic.id.chars().take(6).collect::<String>()
                                        )
                                    } else {
                                        topic.name
                                    },
                                    members: topic.members,
                                }),
                                error: None,
                            }),
                            Err(error) => em.emit(BackendEvent::TopicLookup {
                                topic_id,
                                info: None,
                                error: Some(error.to_string()),
                            }),
                        }
                    });
                }
            }
            Command::JoinTopic {
                account_id,
                topic_id,
                message,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::JoinFinished {
                        account_id,
                        topic_id,
                        ok: false,
                        error: "account is not connected".into(),
                    });
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let msg = if message.trim().is_empty() {
                        None
                    } else {
                        Some(message)
                    };
                    match client
                        .join_topic(topic_id.clone(), msg, Some("desktop".into()))
                        .await
                    {
                        Ok(()) => {
                            em.emit(BackendEvent::JoinFinished {
                                account_id: account_id.clone(),
                                topic_id,
                                ok: true,
                                error: String::new(),
                            });
                            let callback = Box::new(SyncCallback {
                                account_id,
                                emitter: em.clone(),
                            });
                            client
                                .sync_conversations(
                                    None, None, None, None, 50, false, None, None, None, callback,
                                )
                                .await;
                        }
                        Err(error) => em.emit(BackendEvent::JoinFinished {
                            account_id,
                            topic_id,
                            ok: false,
                            error: error.to_string(),
                        }),
                    }
                });
            }
            Command::LookupUser {
                account_id,
                user_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        match client.get_user(user_id.clone(), true).await {
                            Some(user) if !user.is_partial => {
                                let name = if user.name.trim().is_empty() {
                                    user.user_id.clone()
                                } else {
                                    user.name.clone()
                                };
                                em.emit(BackendEvent::UserLookup {
                                    user_id,
                                    profile: Some(UserView {
                                        user_id: user.user_id,
                                        name,
                                        remark: user.remark,
                                        is_contact: user.is_contact,
                                    }),
                                    error: None,
                                });
                            }
                            _ => em.emit(BackendEvent::UserLookup {
                                user_id,
                                profile: None,
                                error: Some("not found".into()),
                            }),
                        }
                    });
                }
            }
            Command::ListContacts {
                account_id,
                offset,
                limit,
                keyword,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client
                        .list_contacts(offset as u32, limit, keyword)
                        .await
                    {
                        Ok(result) => em.emit(BackendEvent::ContactsLoaded {
                            account_id,
                            contacts: result
                                .items
                                .into_iter()
                                .map(contact_from_sdk)
                                .collect(),
                            total: result.total,
                            offset: result.offset,
                            append: offset > 0,
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactsLoaded {
                            account_id,
                            contacts: Vec::new(),
                            total: 0,
                            offset,
                            append: offset > 0,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::UpdateContact {
                account_id,
                user_id,
                is_contact,
                is_star,
                is_blocked,
                remark,
                source,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::ContactUpdated {
                        account_id,
                        user_id,
                        contact: None,
                        is_contact: false,
                        error: Some("account is not connected".into()),
                    });
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let form = ContactUpdateForm {
                        is_contact,
                        is_star,
                        is_blocked,
                        remark,
                        source,
                    };
                    match client.update_contact(user_id.clone(), form).await {
                        Ok(contact) => {
                            let contact = contact_from_sdk(contact);
                            em.emit(BackendEvent::ContactUpdated {
                                account_id,
                                user_id,
                                is_contact: contact.is_contact,
                                contact: Some(contact),
                                error: None,
                            });
                        }
                        Err(error) => em.emit(BackendEvent::ContactUpdated {
                            account_id,
                            user_id,
                            is_contact: false,
                            contact: None,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::ListContactRequests { account_id } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client.list_contact_requests().await {
                        Ok(result) => em.emit(BackendEvent::ContactRequestsLoaded {
                            account_id,
                            incoming: result
                                .incoming
                                .into_iter()
                                .map(contact_request_from_sdk)
                                .collect(),
                            outgoing: result
                                .outgoing
                                .into_iter()
                                .map(contact_request_from_sdk)
                                .collect(),
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactRequestsLoaded {
                            account_id,
                            incoming: Vec::new(),
                            outgoing: Vec::new(),
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::UpdateContactSettings {
                account_id,
                allow_add_contact,
                require_contact_approval,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let form = ContactSettingsUpdateForm {
                        allow_add_contact,
                        require_contact_approval,
                    };
                    match client.update_contact_settings(form).await {
                        Ok(settings) => em.emit(BackendEvent::ContactSettingsLoaded {
                            account_id,
                            settings: ContactPrivacy {
                                allow_add_contact: settings.allow_add_contact,
                                require_contact_approval: settings.require_contact_approval,
                            },
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactSettingsLoaded {
                            account_id,
                            settings: ContactPrivacy::default(),
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::LoadContactSettings { account_id } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client.get_contact_settings().await {
                        Ok(settings) => em.emit(BackendEvent::ContactSettingsLoaded {
                            account_id,
                            settings: ContactPrivacy {
                                allow_add_contact: settings.allow_add_contact,
                                require_contact_approval: settings.require_contact_approval,
                            },
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactSettingsLoaded {
                            account_id,
                            settings: ContactPrivacy::default(),
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::AddContact {
                account_id,
                user_id,
                reason,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client.add_contact(user_id.clone(), reason).await {
                        Ok(result) => em.emit(BackendEvent::ContactAdded {
                            account_id,
                            user_id,
                            status: result.status,
                            contact: result.contact.map(contact_from_sdk),
                            request: result.request.map(contact_request_from_sdk),
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactAdded {
                            account_id,
                            user_id,
                            status: "failed".into(),
                            contact: None,
                            request: None,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::RespondContactRequest {
                account_id,
                request_id,
                accept,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client
                        .respond_contact_request(request_id.clone(), accept)
                        .await
                    {
                        Ok(request) => em.emit(BackendEvent::ContactRequestUpdated {
                            account_id,
                            request_id,
                            request: Some(contact_request_from_sdk(request)),
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactRequestUpdated {
                            account_id,
                            request_id,
                            request: None,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::CancelContactRequest {
                account_id,
                request_id,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    continue;
                };
                let client = session.client.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    match client.cancel_contact_request(request_id.clone()).await {
                        Ok(request) => em.emit(BackendEvent::ContactRequestUpdated {
                            account_id,
                            request_id,
                            request: Some(contact_request_from_sdk(request)),
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ContactRequestUpdated {
                            account_id,
                            request_id,
                            request: None,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
            Command::OpenDirectChat {
                account_id,
                user_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        match client.create_chat(user_id.clone()).await {
                            Ok(conversation) => {
                                let mut chat = conversation_to_chat(&conversation);
                                if chat.members < 2 {
                                    chat.members = 2;
                                }
                                em.emit(BackendEvent::DirectChatReady {
                                    account_id,
                                    user_id,
                                    chat,
                                });
                            }
                            Err(error) => em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            }),
                        }
                    });
                }
            }
            Command::Reconnect { account_id } => {
                if let Some(session) = sessions.get(&account_id) {
                    session.client.app_active();
                    emitter.emit(BackendEvent::AccountStatus {
                        account_id,
                        status: AccountStatus::Connecting,
                        reason: None,
                    });
                }
            }
            Command::CheckUpdate { url, manual } => {
                let em = emitter.clone();
                let environment = bootstrap::load().environment().to_string();
                handle.spawn(async move {
                    let current = build_info::version().to_string();
                    let result = update::check_update(&url, &current, &environment).await;
                    match result {
                        Ok(outcome) => em.emit(BackendEvent::UpdateChecked {
                            manual,
                            outcome: Some(outcome),
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::UpdateChecked {
                            manual,
                            outcome: None,
                            error: Some(error),
                        }),
                    }
                });
            }
            Command::DownloadUpdate { info } => {
                let em = emitter.clone();
                let environment = bootstrap::load().environment().to_string();
                handle.spawn(async move {
                    match update::download_update(&info, &environment).await {
                        Ok(pending) => em.emit(BackendEvent::UpdateDownloaded { pending }),
                        Err(error) => em.emit(BackendEvent::UpdateDownloadFailed {
                            version: info.version,
                            error,
                        }),
                    }
                });
            }
            Command::FetchLinkPreview { account_id, url } => {
                let em = emitter.clone();
                let url_for_event = url.clone();
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    handle.spawn(async move {
                        match client.preview_link(url.clone()).await {
                            Ok(preview) => em.emit(BackendEvent::LinkPreview {
                                url: url_for_event,
                                preview: Some(preview),
                                error: None,
                            }),
                            Err(error) => em.emit(BackendEvent::LinkPreview {
                                url: url_for_event,
                                preview: None,
                                error: Some(error.to_string()),
                            }),
                        }
                    });
                } else {
                    em.emit(BackendEvent::LinkPreview {
                        url: url_for_event,
                        preview: None,
                        error: Some("account is not connected".into()),
                    });
                }
            }
            Command::OAuthExchange { request } => {
                let em = emitter.clone();
                handle.spawn(async move {
                    let endpoint = request.endpoint.clone();
                    match oauth::exchange_code(&request).await {
                        Ok(identity) => em.emit(BackendEvent::OAuthToken {
                            endpoint,
                            token: identity.access_token,
                            email: identity.email,
                            display_name: identity.display_name,
                        }),
                        Err(error) => em.emit(BackendEvent::OAuthFailed { error }),
                    }
                });
            }
            Command::BotAction {
                account_id,
                topic_id,
                message_id,
                action_id,
                value,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let token = session.auth.token.clone();
                    let endpoint = session.auth.endpoint.clone();
                    let em = emitter.clone();
                    let message_id_for_event = message_id.clone();
                    let action_id_for_event = action_id.clone();
                    handle.spawn(async move {
                        let url = format!("{}/api/bot/action", endpoint.trim_end_matches('/'));
                        let client = reqwest::Client::builder()
                            .timeout(std::time::Duration::from_secs(15))
                            .user_agent(build_info::user_agent())
                            .build();
                        let result: Result<(String, String), String> = async {
                            let client = client.map_err(|e| e.to_string())?;
                            let resp = client
                                .post(url)
                                .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
                                .header(reqwest::header::ACCEPT, "application/json")
                                .json(&serde_json::json!({
                                    "topicId": topic_id,
                                    "messageId": message_id,
                                    "actionId": action_id,
                                    "value": value,
                                }))
                                .send()
                                .await
                                .map_err(|e| e.to_string())?;
                            let status = resp.status();
                            let body = resp.text().await.unwrap_or_default();
                            let parsed: serde_json::Value =
                                serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
                            if status.is_success()
                                && parsed.get("ok").and_then(|v| v.as_bool()) != Some(false)
                            {
                                let label = parsed
                                    .get("label")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let actor = parsed
                                    .get("actorName")
                                    .and_then(|v| v.as_str())
                                    .or_else(|| parsed.get("actor").and_then(|v| v.as_str()))
                                    .unwrap_or("")
                                    .to_string();
                                Ok((label, actor))
                            } else {
                                let message = parsed
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string)
                                    .filter(|v| !v.trim().is_empty())
                                    .unwrap_or_else(|| format!("HTTP {status}"));
                                Err(message)
                            }
                        }
                        .await;
                        match result {
                            Ok((label, actor)) => em.emit(BackendEvent::BotActionDone {
                                message_id: message_id_for_event,
                                action_id: action_id_for_event,
                                label,
                                actor,
                                error: None,
                            }),
                            Err(error) => em.emit(BackendEvent::BotActionDone {
                                message_id: message_id_for_event,
                                action_id: action_id_for_event,
                                label: String::new(),
                                actor: String::new(),
                                error: Some(error),
                            }),
                        }
                    });
                } else {
                    emitter.emit(BackendEvent::BotActionDone {
                        message_id,
                        action_id,
                        label: String::new(),
                        actor: String::new(),
                        error: Some("account is not connected".into()),
                    });
                }
            }
            Command::UpdateTopicSettings {
                account_id,
                topic_id,
                private,
                knock_need_verify,
                searchable,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    let em = emitter.clone();
                    handle.spawn(async move {
                        match client
                            .update_topic_settings(
                                topic_id.clone(),
                                Some(private),
                                Some(knock_need_verify),
                                Some(searchable),
                            )
                            .await
                        {
                            Ok(()) => {
                                em.emit(BackendEvent::TopicSettings {
                                    topic_id,
                                    settings: GroupSettingsView {
                                        require_approval: knock_need_verify,
                                        allow_join: !private,
                                        searchable,
                                    },
                                });
                            }
                            Err(error) => em.emit(BackendEvent::OperationFailed {
                                message: error.to_string(),
                            }),
                        }
                    });
                }
            }
            Command::UpdateProfile {
                account_id,
                display_name,
                avatar_path,
            } => {
                let Some(session) = sessions.get(&account_id) else {
                    emitter.emit(BackendEvent::ProfileUpdated {
                        account_id,
                        display_name: None,
                        avatar_url: None,
                        error: Some("account is not connected".into()),
                    });
                    continue;
                };
                let client = session.client.clone();
                let token = session.auth.token.clone();
                let endpoint = session.auth.endpoint.clone();
                let em = emitter.clone();
                handle.spawn(async move {
                    let mut avatar_url = None;
                    if let Some(path) = avatar_path {
                        let file_name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| "avatar.png".into());
                        let attachment = restsend_sdk::models::Attachment::from_local(
                            &file_name,
                            &path.to_string_lossy(),
                            false,
                        );
                        let uploader =
                            format!("{}/api/attachment/upload", endpoint.trim_end_matches('/'));
                        let (_cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
                        match restsend_sdk::media::upload_file(
                            uploader,
                            Some(token.as_str()),
                            attachment,
                            Box::new(NoopUpload),
                            cancel_rx,
                        )
                        .await
                        {
                            Ok(Some(upload)) => {
                                let mut url = upload.path;
                                if url.starts_with('/') {
                                    url = format!("{}{}", endpoint.trim_end_matches('/'), url);
                                }
                                avatar_url = Some(url);
                            }
                            Ok(None) => {
                                em.emit(BackendEvent::ProfileUpdated {
                                    account_id,
                                    display_name: None,
                                    avatar_url: None,
                                    error: Some("upload failed".into()),
                                });
                                return;
                            }
                            Err(error) => {
                                em.emit(BackendEvent::ProfileUpdated {
                                    account_id,
                                    display_name: None,
                                    avatar_url: None,
                                    error: Some(error.to_string()),
                                });
                                return;
                            }
                        }
                    }
                    let display = display_name
                        .map(|name| name.trim().to_string())
                        .filter(|name| !name.is_empty());
                    match client
                        .update_profile(display.clone(), avatar_url.clone())
                        .await
                    {
                        Ok(()) => em.emit(BackendEvent::ProfileUpdated {
                            account_id,
                            display_name: display,
                            avatar_url,
                            error: None,
                        }),
                        Err(error) => em.emit(BackendEvent::ProfileUpdated {
                            account_id,
                            display_name: None,
                            avatar_url: None,
                            error: Some(error.to_string()),
                        }),
                    }
                });
            }
        }
    }
}

async fn load_group_members(
    client: &Arc<Client>,
    topic_id: &str,
    my_id: &str,
) -> restsend_sdk::Result<Vec<GroupMember>> {
    let topic = client.get_topic(topic_id.to_string()).await?;
    let result = client
        .get_topic_members(topic_id.to_string(), String::new(), 100)
        .await?;
    let members = result
        .items
        .into_iter()
        .map(|user| {
            let display = if user.name.trim().is_empty() {
                user.user_id.clone()
            } else {
                user.name.clone()
            };
            GroupMember {
                user_id: user.user_id.clone(),
                name: L::same(display),
                is_admin: topic.admins.iter().any(|id| id == &user.user_id),
                is_owner: topic.owner_id == user.user_id,
                is_me: user.user_id == my_id,
            }
        })
        .collect();
    Ok(members)
}

async fn run_group_action<T>(
    emitter: &Emitter,
    account_id: &str,
    topic_id: &str,
    action: &str,
    target: Option<String>,
    future: impl std::future::Future<Output = restsend_sdk::Result<T>>,
) {
    match future.await {
        Ok(_) => emitter.emit(BackendEvent::GroupActionDone {
            account_id: account_id.to_string(),
            topic_id: topic_id.to_string(),
            action: action.to_string(),
            target,
        }),
        Err(error) => emitter.emit(BackendEvent::OperationFailed {
            message: error.to_string(),
        }),
    }
}

fn start_session(
    sessions: &mut HashMap<String, Session>,
    info: AuthInfo,
    emitter: &Emitter,
    handle: &tokio::runtime::Handle,
) {
    let account_id = session_key(&info.endpoint, &info.user_id);
    if sessions.contains_key(&account_id) {
        return;
    }
    let root = platform::account_dir(&account_id);
    let root_string = root.to_string_lossy().to_string();
    let _ = std::fs::create_dir_all(root.join("tmp"));
    let client = Client::new(root_string.clone(), "restsend".into(), &info);
    client.set_callback(Some(Box::new(RsBridge {
        account_id: account_id.clone(),
        user_id: info.user_id.clone(),
        emitter: emitter.clone(),
    })));
    sessions.insert(
        account_id.clone(),
        Session {
            client: client.clone(),
            auth: info,
        },
    );
    let em = emitter.clone();
    let client_connect = client.clone();
    let account = account_id.clone();
    handle.spawn(async move {
        if let Ok(cached) = client_connect.list_cached_conversations(200).await {
            if !cached.is_empty() {
                let chats: Vec<Chat> = cached.iter().map(conversation_to_chat).collect();
                em.emit(BackendEvent::Conversations {
                    account_id: account.clone(),
                    chats,
                });
            }
        }
        client_connect.connect().await;
        let callback = Box::new(SyncCallback {
            account_id: account_id.clone(),
            emitter: em.clone(),
        });
        client_connect
            .sync_conversations(
                None, None, None, None, 50, false, None, None, None, callback,
            )
            .await;
    });
}

async fn update_reaction(
    client: &Client,
    topic_id: &str,
    chat_id: &str,
    kind: &str,
    add: bool,
) -> restsend_sdk::Result<Vec<Reaction>> {
    let log = client
        .get_chat_log(topic_id.to_string(), chat_id.to_string())
        .await
        .ok_or_else(|| restsend_sdk::Error::Other("message not found".into()))?;
    let mut extra: HashMap<String, String> = log.content.extra.clone().unwrap_or_default();
    let mut map: HashMap<String, u32> = extra
        .get("rs.reactions")
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    if add {
        map.insert(kind.to_string(), 1);
    } else {
        map.remove(kind);
    }
    let reactions = reactions_from_map(&map, true);
    if map.is_empty() {
        extra.remove("rs.reactions");
    } else {
        extra.insert(
            "rs.reactions".into(),
            serde_json::to_string(&map).unwrap_or_else(|_| "{}".into()),
        );
    }
    client
        .do_update_extra(topic_id.to_string(), chat_id.to_string(), Some(extra), None)
        .await?;
    Ok(reactions)
}

fn reactions_from_map(map: &HashMap<String, u32>, mine: bool) -> Vec<Reaction> {
    let mut out = Vec::new();
    for kind in ReactionKind::ALL {
        if let Some(count) = map.get(kind.key()) {
            if *count > 0 {
                out.push(Reaction {
                    kind,
                    count: *count,
                    mine,
                });
            }
        }
    }
    out
}

fn parse_reactions(extra: &Option<HashMap<String, String>>, mine: bool) -> Vec<Reaction> {
    let Some(map) = extra
        .as_ref()
        .and_then(|e| e.get("rs.reactions"))
        .and_then(|text| serde_json::from_str::<HashMap<String, u32>>(text).ok())
    else {
        return Vec::new();
    };
    reactions_from_map(&map, mine)
}

struct RsBridge {
    account_id: String,
    user_id: String,
    emitter: Emitter,
    // (kept in one struct so the callback remains Send + Sync)
}

impl RsCallback for RsBridge {
    fn on_connected(&self) {
        self.emitter.emit(BackendEvent::AccountStatus {
            account_id: self.account_id.clone(),
            status: AccountStatus::Online,
            reason: None,
        });
    }

    fn on_connecting(&self) {
        self.emitter.emit(BackendEvent::AccountStatus {
            account_id: self.account_id.clone(),
            status: AccountStatus::Connecting,
            reason: None,
        });
    }

    fn on_token_expired(&self, reason: String) {
        self.emitter.emit(BackendEvent::AccountStatus {
            account_id: self.account_id.clone(),
            status: AccountStatus::NeedsReauth,
            reason: Some(reason),
        });
    }

    fn on_net_broken(&self, reason: String) {
        self.emitter.emit(BackendEvent::AccountStatus {
            account_id: self.account_id.clone(),
            status: AccountStatus::Offline,
            reason: Some(reason),
        });
    }

    fn on_kickoff_by_other_client(&self, reason: String) {
        self.emitter.emit(BackendEvent::AccountStatus {
            account_id: self.account_id.clone(),
            status: AccountStatus::NeedsReauth,
            reason: Some(reason),
        });
    }

    fn on_topic_typing(&self, topic_id: String, message: Option<String>) {
        let user_id = message
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        self.emitter.emit(BackendEvent::Typing {
            account_id: self.account_id.clone(),
            topic_id,
            user_id,
        });
    }

    fn on_new_message(&self, topic_id: String, message: ChatRequest) -> ChatRequestStatus {
        let Some(content) = message.content.as_ref() else {
            return ChatRequestStatus::default();
        };
        let ctype = content.content_type.as_str();
        if message.attendee == self.user_id {
            // Own echoes are reconciled through SendAccepted/acks; ignore them here.
            return ChatRequestStatus::default();
        }
        if ctype == "update.extra" {
            let target = content.text.clone();
            let reactions = parse_reactions(&content.extra, false);
            self.emitter.emit(BackendEvent::Reactions {
                account_id: self.account_id.clone(),
                topic_id,
                target_id: target,
                reactions,
            });
            return ChatRequestStatus::default();
        }
        if ctype == "recall" {
            self.emitter.emit(BackendEvent::RecallApplied {
                account_id: self.account_id.clone(),
                topic_id,
                chat_id: content.text.clone(),
            });
            return ChatRequestStatus::default();
        }
        let sender = if message.attendee.is_empty() {
            "?"
        } else {
            message.attendee.as_str()
        };
        let mut ui_message = message_from_content(
            &message.chat_id,
            sender,
            &message.created_at,
            content,
            false,
            Some(&topic_id),
        );
        ui_message.reactions = parse_reactions(&content.extra, false);
        let mentioned =
            content.mentions.iter().any(|id| id == &self.user_id) || content.mention_all;
        self.emitter.emit(BackendEvent::Incoming {
            account_id: self.account_id.clone(),
            topic_id,
            message: ui_message,
            mentioned,
        });
        ChatRequestStatus::default()
    }

    fn on_conversations_updated(&self, conversations: Vec<Conversation>, _total: Option<i64>) {
        let chats: Vec<Chat> = conversations.iter().map(conversation_to_chat).collect();
        if chats.is_empty() {
            return;
        }
        self.emitter.emit(BackendEvent::Conversations {
            account_id: self.account_id.clone(),
            chats,
        });
    }

    fn on_conversation_removed(&self, conversation_id: String) {
        self.emitter.emit(BackendEvent::ChatRemoved {
            account_id: self.account_id.clone(),
            topic_id: conversation_id,
        });
    }
}

struct SyncCallback {
    account_id: String,
    emitter: Emitter,
}

impl SyncConversationsCallback for SyncCallback {
    fn on_fail(&self, e: restsend_sdk::Error) {
        self.emitter.emit(BackendEvent::OperationFailed {
            message: format!("{}: {e}", self.account_id),
        });
    }
}

struct LogsCallback {
    account_id: String,
    topic_id: String,
    current_user: String,
    emitter: Emitter,
}

impl SyncChatLogsCallback for LogsCallback {
    fn on_success(&self, result: GetChatLogsResult) {
        let messages = logs_to_messages(&result.items, Some(&self.current_user));
        self.emitter.emit(BackendEvent::Logs {
            account_id: self.account_id.clone(),
            topic_id: self.topic_id.clone(),
            messages,
        });
    }

    fn on_fail(&self, e: restsend_sdk::Error) {
        self.emitter.emit(BackendEvent::OperationFailed {
            message: e.to_string(),
        });
    }
}

struct DownloadBridge {
    account_id: String,
    topic_id: String,
    message_id: String,
    emitter: Emitter,
}

impl DownloadCallback for DownloadBridge {
    fn on_success(&self, _url: String, file_name: String) {
        self.emitter.emit(BackendEvent::FileReady {
            account_id: self.account_id.clone(),
            topic_id: self.topic_id.clone(),
            message_id: self.message_id.clone(),
            path: PathBuf::from(file_name),
        });
    }

    fn on_fail(&self, e: restsend_sdk::Error) {
        self.emitter.emit(BackendEvent::DownloadFailed {
            message_id: self.message_id.clone(),
            reason: e.to_string(),
        });
    }
}

struct SendCallback {
    account_id: String,
    local_id: String,
    emitter: Emitter,
}

impl MessageCallback for SendCallback {
    fn on_ack(&self, req: ChatRequest) {
        self.emitter.emit(BackendEvent::SendAccepted {
            account_id: self.account_id.clone(),
            local_id: self.local_id.clone(),
            chat_id: req.chat_id,
        });
    }

    fn on_fail(&self, reason: String) {
        self.emitter.emit(BackendEvent::SendFailed {
            account_id: self.account_id.clone(),
            local_id: self.local_id.clone(),
            reason,
        });
    }
}

fn format_time(raw: &str) -> String {
    // Server timestamps can carry any offset (or be UTC); always show local time.
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return dt.with_timezone(&chrono::Local).format("%H:%M").to_string();
    }
    if let Some(pos) = raw.find('T') {
        if let Some(rest) = raw.get(pos + 1..) {
            if rest.as_bytes().get(2) == Some(&b':') {
                if let Some(candidate) = rest.get(..5) {
                    return candidate.to_string();
                }
            }
        }
    }
    now_hhmm()
}

fn first_char(text: &str) -> String {
    text.chars()
        .find(|c| !c.is_whitespace())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into())
}

fn display_name_for_conversation(conv: &Conversation) -> String {
    if !conv.name.trim().is_empty() {
        return conv.name.clone();
    }
    if conv.multiple {
        format!(
            "Group · {}",
            conv.topic_id.chars().take(6).collect::<String>()
        )
    } else if !conv.attendee.trim().is_empty() {
        conv.attendee
            .split('@')
            .next()
            .unwrap_or(&conv.attendee)
            .to_string()
    } else if !conv.last_sender_id.trim().is_empty() {
        conv.last_sender_id
            .split('@')
            .next()
            .unwrap_or(&conv.last_sender_id)
            .to_string()
    } else {
        "Conversation".to_string()
    }
}

fn preview_of(content: Option<&Content>) -> String {
    let Some(content) = content else {
        return String::new();
    };
    match content.content_type.as_str() {
        "text" | "link" | "location" => content.text.clone(),
        "markdown" => content
            .text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .to_string(),
        "bot.card" => content
            .extra
            .as_ref()
            .and_then(|extra| extra.get("rs.bot.card"))
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|value| {
                value
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| content.text.clone()),
        "image" => "[Image]".to_string(),
        "voice" => "[Voice]".to_string(),
        "video" => "[Video]".to_string(),
        "file" => "[File]".to_string(),
        "recall" | "recalled" => "Message recalled".to_string(),
        _ => content.text.clone(),
    }
}

fn contact_request_from_sdk(request: SdkContactRequest) -> ContactRequestView {
    ContactRequestView {
        id: request.id,
        from_user_id: request.from_user_id,
        to_user_id: request.to_user_id,
        from_name: request.from_name,
        from_avatar: request.from_avatar,
        to_name: request.to_name,
        to_avatar: request.to_avatar,
        reason: request.reason,
        status: request.status,
        created_at: request.created_at,
        updated_at: request.updated_at,
    }
}

fn contact_from_sdk(contact: SdkContact) -> Contact {
    Contact {
        user_id: contact.user_id,
        name: contact.name,
        avatar: contact.avatar,
        remark: contact.remark,
        is_contact: contact.is_contact,
        is_star: contact.is_star,
        is_blocked: contact.is_blocked,
        source: contact.source,
        updated_at: contact.updated_at,
    }
}

fn conversation_to_chat(conv: &Conversation) -> Chat {
    let name = display_name_for_conversation(conv);
    let kind = if conv.multiple {
        ChatKind::Group
    } else {
        ChatKind::Direct
    };
    let hue = Hue::from_seed(&conv.topic_id);
    // Real chats start with an initials avatar; group names arrive from
    // `get_topic` once the conversation is opened.
    let avatar = Avatar::Initials {
        initials: L::same(first_char(&name)),
        hue,
    };
    let preview = preview_of(conv.last_message.as_ref());
    let time = if conv.last_message_at.is_empty() {
        String::new()
    } else {
        format_time(&conv.last_message_at)
    };
    let tag = conv.tags.as_ref().and_then(|tags| {
        tags.iter()
            .find(|t| !t.label.trim().is_empty() || !t.id.trim().is_empty())
            .map(|t| {
                let label = if t.label.trim().is_empty() {
                    t.id.trim()
                } else {
                    t.label.trim()
                };
                L::same(label)
            })
    });
    Chat {
        id: conv.topic_id.clone(),
        topic_id: conv.topic_id.clone(),
        name: L::same(name),
        kind,
        avatar,
        presence: L::same(if conv.multiple {
            format!("{} members", conv.members.max(1))
        } else {
            String::new()
        }),
        preview: L::same(preview),
        time: L::same(time),
        unread: conv.unread.max(0) as u32,
        mentions: 0,
        pinned: conv.sticky,
        muted: conv.mute,
        remark: conv
            .remark
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .map(L::same),
        source: conv.source.trim().to_string(),
        tag,
        thread: None,
        messages: Vec::new(),
        draft: String::new(),
        reply_to: None,
        picker_for: None,
        members: conv.members.max(1) as u32,
    }
}

fn format_bytes(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{} KB", size / 1024)
    } else {
        format!("{size} B")
    }
}

/// `replyContent` is a JSON snapshot of the original `Content` on current
/// servers (and sometimes plain text on older ones). Turn it into a short
/// human-readable preview plus the quoted sender, never raw JSON.
fn parse_reply_preview(raw: &str) -> (String, Option<String>) {
    let raw = raw.trim();
    if raw.is_empty() {
        return ("…".to_string(), None);
    }
    let mut value: serde_json::Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) => return (ellipsize(raw.replace('\n', " "), 120), None),
    };
    // Some servers double-encode the snapshot as a JSON string.
    if let Some(inner) = value.as_str() {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(inner) {
            value = parsed;
        } else {
            return (ellipsize(inner.to_string(), 120), None);
        }
    }
    let ctype = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let text = value.get("text").and_then(|v| v.as_str()).unwrap_or("");
    let placeholder = value
        .get("placeholder")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let preview = match ctype {
        "text" | "link" | "location" | "invite" => {
            if text.is_empty() {
                value.to_string()
            } else {
                text.to_string()
            }
        }
        "image" => "[Image]".to_string(),
        "voice" => "[Voice]".to_string(),
        "file" => {
            let name = if !placeholder.is_empty() {
                placeholder
            } else {
                text.rsplit('/').next().unwrap_or("file")
            };
            format!("[File] {name}")
        }
        "video" => "[Video]".to_string(),
        "recall" | "recalled" => "Message recalled".to_string(),
        _ if !text.is_empty() => text.to_string(),
        _ => "…".to_string(),
    };
    let sender = value
        .get("senderId")
        .or_else(|| value.get("sender_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    (ellipsize(preview.replace('\n', " "), 160), sender)
}

fn ellipsize(text: String, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text
    } else {
        let mut short: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        short.push('…');
        short
    }
}

fn parse_bot_card(content: &Content) -> Option<BotCard> {
    let extra = content.extra.as_ref()?;
    let raw = extra.get("rs.bot.card")?;
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let text_at = |key: &str| -> String {
        value
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let title = text_at("title");
    let markdown = text_at("markdown");
    if title.is_empty() && markdown.is_empty() {
        return None;
    }
    let template = match text_at("template").to_ascii_lowercase().as_str() {
        "blue" | "info" => BotCardTemplate::Blue,
        "green" | "success" => BotCardTemplate::Green,
        "orange" | "warning" => BotCardTemplate::Orange,
        "red" | "danger" | "error" => BotCardTemplate::Red,
        "turquoise" | "teal" => BotCardTemplate::Teal,
        _ => BotCardTemplate::Neutral,
    };
    let fields = value
        .get("fields")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let label = item.get("label").and_then(|v| v.as_str()).unwrap_or("");
                    let value = item.get("value").and_then(|v| v.as_str()).unwrap_or("");
                    (!label.trim().is_empty() || !value.trim().is_empty()).then(|| BotCardField {
                        label: L::same(label.trim()),
                        value: L::same(value.trim()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let actions = value
        .get("actions")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("id").and_then(|v| v.as_str())?.trim().to_string();
                    if id.is_empty() {
                        return None;
                    }
                    let label = item
                        .get("label")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| id.clone());
                    let url = item
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|v| {
                            !v.is_empty() && (v.starts_with("http://") || v.starts_with("https://"))
                        })
                        .map(str::to_string);
                    let action_value = item.get("value").and_then(|v| match v {
                        serde_json::Value::Null => None,
                        serde_json::Value::String(s) => {
                            let trimmed = s.trim();
                            (!trimmed.is_empty()).then(|| trimmed.to_string())
                        }
                        other => Some(other.to_string()),
                    });
                    let confirm = item
                        .get("confirm")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(L::same);
                    let action_type = item
                        .get("actionType")
                        .or_else(|| item.get("action_type"))
                        .or_else(|| item.get("type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(if url.is_some() { "url" } else { "callback" })
                        .trim()
                        .to_ascii_lowercase();
                    let style = item
                        .get("style")
                        .and_then(|v| v.as_str())
                        .unwrap_or("default")
                        .trim()
                        .to_ascii_lowercase();
                    Some(BotCardAction {
                        id,
                        label: L::same(label),
                        style,
                        action_type,
                        url,
                        value: action_value,
                        confirm,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let resolved = extra
        .get("rs.bot.action_result")
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .and_then(|result| {
            let label = result.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let actor = result
                .get("userName")
                .or_else(|| result.get("user_id"))
                .or_else(|| result.get("userId"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let label = if label.trim().is_empty() {
                result
                    .get("actionId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
            } else {
                label
            };
            let note = match (label.trim().is_empty(), actor.trim().is_empty()) {
                (false, false) => format!("{} · {}", label.trim(), actor.trim()),
                (false, true) => label.trim().to_string(),
                (true, false) => actor.trim().to_string(),
                (true, true) => String::new(),
            };
            (!note.is_empty()).then(|| L::same(note))
        });
    Some(BotCard {
        title: L::same(title),
        subtitle: (!text_at("subtitle").is_empty()).then(|| L::same(text_at("subtitle"))),
        markdown: L::same(markdown),
        template,
        fields,
        actions,
        footer: (!text_at("footer").is_empty()).then(|| L::same(text_at("footer"))),
        bot_id: extra.get("rs.bot.id").cloned(),
        resolved,
    })
}

fn message_from_content(
    chat_id: &str,
    sender_id: &str,
    created_at: &str,
    content: &Content,
    mine: bool,
    _topic_id: Option<&str>,
) -> Message {
    let ctype = content.content_type.as_str();
    let hue = Hue::from_seed(sender_id);
    let bot_name = content
        .extra
        .as_ref()
        .and_then(|extra| extra.get("rs.bot.name"))
        .map(|name| name.trim())
        .filter(|name| !name.is_empty());
    let name = bot_name
        .map(str::to_string)
        .unwrap_or_else(|| sender_id.split('@').next().unwrap_or(sender_id).to_string());
    let sender = if mine { None } else { Some(L::same(name)) };
    let reply_from_core = if !content.reply.is_empty() {
        let raw = content.reply_content.as_deref().unwrap_or("");
        let (reply_text, reply_sender) = parse_reply_preview(raw);
        Some(Quote {
            sender: reply_sender
                .filter(|s| !s.trim().is_empty())
                .map(|s| L::same(s.split('@').next().unwrap_or(&s).to_string()))
                .unwrap_or_else(|| l("引用", "Quoted")),
            text: L::same(reply_text),
            reply_id: Some(content.reply.clone()),
        })
    } else {
        None
    };
    let kind = match ctype {
        "text" | "link" | "location" | "invite" => MessageKind::Text {
            text: L::same(content.text.clone()),
        },
        "markdown" => MessageKind::Markdown {
            text: L::same(content.text.clone()),
        },
        "bot.card" => match parse_bot_card(content) {
            Some(card) => MessageKind::BotCard(card),
            None => MessageKind::Markdown {
                text: L::same(content.text.clone()),
            },
        },
        "image" => {
            let mut source = content
                .attachment
                .as_ref()
                .map(|a| {
                    if !a.url.is_empty() {
                        ImageSource::Remote(a.url.clone())
                    } else if !a.file_path.is_empty() {
                        ImageSource::File(PathBuf::from(&a.file_path))
                    } else {
                        ImageSource::Unavailable
                    }
                })
                .unwrap_or(ImageSource::Unavailable);
            // Older servers put the attachment URL directly in `text`.
            if matches!(source, ImageSource::Unavailable) && !content.text.is_empty() {
                source = ImageSource::Remote(content.text.clone());
            }
            MessageKind::Image(ImageCard {
                caption: L::same(if content.text.starts_with("http") {
                    String::new()
                } else {
                    content.text.clone()
                }),
                source,
            })
        }
        "voice" => {
            let duration = content.duration.parse::<u32>().unwrap_or(0);
            let mut source = match content.attachment.as_ref() {
                Some(a) if !a.url.is_empty() => VoiceSource::Remote {
                    url: a.url.clone(),
                    is_private: a.is_private,
                },
                Some(a) if !a.file_path.is_empty() => {
                    VoiceSource::File(PathBuf::from(&a.file_path))
                }
                _ => VoiceSource::Unavailable,
            };
            if matches!(source, VoiceSource::Unavailable) && !content.text.is_empty() {
                source = VoiceSource::Remote {
                    url: content.text.clone(),
                    is_private: false,
                };
            }
            MessageKind::Voice(VoiceCard {
                duration_secs: duration,
                waveform: (0..30)
                    .map(|i| 0.3 + ((i * 7 + duration as usize) % 7) as f32 * 0.09)
                    .collect(),
                source,
            })
        }
        "file" => {
            let (name, size, source) = match content.attachment.as_ref() {
                Some(a) => {
                    let name = if a.file_name.is_empty() {
                        a.url.rsplit('/').next().unwrap_or("file").to_string()
                    } else {
                        a.file_name.clone()
                    };
                    let size = format_bytes(a.size.max(0) as u64);
                    let source = if !a.url.is_empty() {
                        FileSource::Remote {
                            url: a.url.clone(),
                            is_private: a.is_private,
                        }
                    } else if !a.file_path.is_empty() {
                        FileSource::Local(PathBuf::from(&a.file_path))
                    } else {
                        FileSource::Unavailable
                    };
                    (name, size, source)
                }
                // Older servers encode files as `{ type: file, text: url, placeholder: name, size }`.
                None if !content.text.is_empty() => {
                    let name = if !content.placeholder.is_empty() {
                        content.placeholder.clone()
                    } else {
                        content
                            .text
                            .rsplit('/')
                            .next()
                            .unwrap_or("file")
                            .to_string()
                    };
                    (
                        name,
                        format_bytes(content.size),
                        FileSource::Remote {
                            url: content.text.clone(),
                            is_private: false,
                        },
                    )
                }
                None => ("file".to_string(), "—".to_string(), FileSource::Unavailable),
            };
            MessageKind::File(FileCard {
                name: L::same(name),
                size: L::same(size),
                source,
            })
        }
        "recall" | "recalled" => MessageKind::Recalled,
        other => {
            if other.starts_with("topic.") || other.starts_with("conversation.") {
                MessageKind::Divider {
                    label: L::same(if content.text.is_empty() {
                        "Conversation updated".to_string()
                    } else {
                        content.text.clone()
                    }),
                }
            } else if content.text.is_empty() {
                MessageKind::Text {
                    text: l("[Unsupported message]", "[Unsupported message]"),
                }
            } else {
                MessageKind::Text {
                    text: L::same(content.text.clone()),
                }
            }
        }
    };
    Message {
        id: chat_id.to_string(),
        from: if mine { Sender::Me } else { Sender::Them },
        sender,
        hue,
        time: format_time(created_at),
        kind,
        reactions: parse_reactions(&content.extra, mine),
        quote: reply_from_core,
        status: None,
    }
}

/// Converts a page of core logs in ascending sequence order. Both cached pages
/// and network pages may arrive newest-first; the UI always wants oldest-first.
fn logs_to_messages(items: &[ChatLog], current_user: Option<&str>) -> Vec<Message> {
    let mut logs: Vec<&ChatLog> = items.iter().collect();
    logs.sort_by(|a, b| {
        a.seq
            .cmp(&b.seq)
            .then_with(|| a.created_at.cmp(&b.created_at))
    });
    logs.into_iter()
        .filter_map(|log| chat_log_to_message(log, current_user, 0))
        .collect()
}

/// Converts a core `ChatLog` into a display message. `current_user` is the
/// account's own id. A zero limit is unused; `limit` is kept for future paging.
fn chat_log_to_message(log: &ChatLog, current_user: Option<&str>, limit: usize) -> Option<Message> {
    let _ = limit;
    let content = &log.content;
    let ctype = content.content_type.as_str();
    if ctype == "update.extra" || ctype == "none" || ctype == "" || ctype == "recall" {
        // Update/recall control records are applied to their target message instead.
        return None;
    }
    let mine =
        current_user.is_some_and(|u| u == log.sender_id) || log.sender_id.is_empty() && false;
    let mut message = message_from_content(
        &log.id,
        &log.sender_id,
        &log.created_at,
        content,
        mine,
        Some(&log.topic_id),
    );
    if log.recall || ctype == "recall" || ctype == "recalled" {
        message.kind = MessageKind::Recalled;
    }
    if mine && !message.is_recalled() {
        message.status = Some(match log.status {
            ChatLogStatus::Sending | ChatLogStatus::Uploading => MessageStatus::Sending,
            ChatLogStatus::SendFailed => MessageStatus::Failed,
            ChatLogStatus::Read => MessageStatus::Read,
            _ if log.read => MessageStatus::Read,
            _ => MessageStatus::Sent,
        });
    }
    let _ = Lang::Zh;
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_keys_normalise_endpoint() {
        assert_eq!(
            session_key("https://IM.example.com/", "a@b.c"),
            "https://im.example.com|a@b.c"
        );
        assert_ne!(
            session_key("https://im.example.com", "a@b.c"),
            session_key("https://other", "a@b.c")
        );
    }

    #[test]
    fn time_prefers_rfc3339_wall_clock() {
        let raw = "2026-07-09T10:42:00+08:00";
        let expected = chrono::DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string();
        assert_eq!(format_time(raw), expected);
        assert_eq!(
            format_time("2026-07-09 10:42"),
            format_time("2026-07-09 10:42")
        );
    }

    #[test]
    fn reaction_map_round_trips_known_kinds() {
        let mut map = HashMap::new();
        map.insert("like".to_string(), 3);
        map.insert("unknown".to_string(), 9);
        let parsed = reactions_from_map(&map, true);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].kind, ReactionKind::Like);
        assert_eq!(parsed[0].count, 3);
        assert!(parsed[0].mine);
        let mut extra = HashMap::new();
        extra.insert(
            "rs.reactions".to_string(),
            r#"{"love":2,"star":1}"#.to_string(),
        );
        let from_extra = parse_reactions(&Some(extra), false);
        assert_eq!(from_extra.len(), 2);
        assert!(from_extra.iter().all(|r| !r.mine));
    }

    fn log(content_type: &str, text: &str, sender: &str) -> ChatLog {
        let mut content = Content::default();
        content.content_type = content_type.into();
        content.text = text.into();
        ChatLog {
            topic_id: "topic".into(),
            id: "m1".into(),
            seq: 1,
            created_at: "2026-07-09T10:42:00+08:00".into(),
            sender_id: sender.into(),
            content,
            read: false,
            recall: false,
            status: ChatLogStatus::Sent,
            cached_at: 0,
            is_countable: true,
        }
    }

    #[test]
    fn chat_logs_convert_to_display_messages() {
        let own = log("text", "hello", "ada");
        let msg = chat_log_to_message(&own, Some("ada"), 0).unwrap();
        assert_eq!(msg.from, Sender::Me);
        assert_eq!(msg.time, format_time("2026-07-09T10:42:00+08:00"));
        assert_eq!(msg.plain_text(Lang::En).as_deref(), Some("hello"));
        assert_eq!(msg.status, Some(MessageStatus::Sent));
        // Control records are not rendered as messages.
        assert!(chat_log_to_message(&log("update.extra", "m1", "ada"), Some("ada"), 0).is_none());
        assert!(chat_log_to_message(&log("recall", "m1", "ada"), Some("ada"), 0).is_none());
        // A recalled original becomes the centred recalled state.
        let mut recalled = log("text", "secret", "ada");
        recalled.recall = true;
        recalled.read = true;
        let msg = chat_log_to_message(&recalled, Some("ada"), 0).unwrap();
        assert!(msg.is_recalled());
        assert_eq!(msg.status, None);
        // Images and voice become rich cards with fallbacks.
        let img = chat_log_to_message(&log("image", "", "bob"), Some("ada"), 0).unwrap();
        assert!(matches!(img.kind, MessageKind::Image(_)));
        let mut voice = log("voice", "", "bob");
        voice.content.duration = "24".into();
        let voice = chat_log_to_message(&voice, Some("ada"), 0).unwrap();
        match voice.kind {
            MessageKind::Voice(card) => assert_eq!(card.duration_secs, 24),
            _ => panic!("expected voice"),
        }
        let sys =
            chat_log_to_message(&log("topic.update", "renamed", "bob"), Some("ada"), 0).unwrap();
        assert!(matches!(sys.kind, MessageKind::Divider { .. }));
    }

    #[test]
    fn log_pages_are_ordered_oldest_first() {
        let mut second = log("text", "second", "bob");
        second.id = "m2".into();
        second.seq = 2;
        second.created_at = "2026-07-09T10:43:00+08:00".into();
        let mut first = log("text", "first", "bob");
        first.id = "m1".into();
        first.seq = 1;
        // Core pages can arrive newest-first.
        let ordered = logs_to_messages(&[second, first], Some("ada"));
        let texts: Vec<_> = ordered
            .iter()
            .filter_map(|m| m.plain_text(Lang::En))
            .collect();
        assert_eq!(texts, vec!["first".to_string(), "second".to_string()]);
        assert_eq!(ordered[0].time, format_time("2026-07-09T10:42:00+08:00"));
        assert_eq!(ordered[1].time, format_time("2026-07-09T10:43:00+08:00"));
    }

    #[test]
    fn format_time_handles_malformed_unicode_timestamps() {
        let _ = format_time("xT中文时间");
        let _ = format_time("xT中");
        let _ = format_time("xT\u{1f600}");
    }

    #[test]
    fn conversation_snapshots_become_chat_rows() {
        let mut conv = Conversation::new("topic_group_1");
        conv.multiple = true;
        conv.unread = 3;
        conv.sticky = true;
        conv.members = 5;
        conv.last_message = Some({
            let mut c = Content::default();
            c.content_type = "image".into();
            c
        });
        conv.last_message_at = "2026-07-09T09:30:00+08:00".into();
        let chat = conversation_to_chat(&conv);
        assert_eq!(chat.id, "topic_group_1");
        assert_eq!(chat.kind, ChatKind::Group);
        assert_eq!(chat.unread, 3);
        assert!(chat.pinned);
        assert_eq!(chat.preview.zh, "[Image]");
        assert_eq!(chat.time.zh, format_time("2026-07-09T09:30:00+08:00"));
        assert!(chat.name.zh.starts_with("Group · "));
        assert!(chat.messages.is_empty());
    }

    #[test]
    fn reply_preview_decodes_json_snapshots_and_legacy_text() {
        let raw = r#"{"type":"text","text":"关于置顶设置，我们再确认一下。","senderId":"bob"}"#;
        assert_eq!(
            parse_reply_preview(raw),
            (
                "关于置顶设置，我们再确认一下。".to_string(),
                Some("bob".to_string())
            )
        );
        assert_eq!(
            parse_reply_preview(&serde_json::to_string(raw).unwrap()),
            (
                "关于置顶设置，我们再确认一下。".to_string(),
                Some("bob".to_string())
            )
        );
        assert_eq!(
            parse_reply_preview(r#"{"type":"file","placeholder":"a.pdf","text":"u"}"#),
            ("[File] a.pdf".to_string(), None)
        );
        assert_eq!(
            parse_reply_preview(r#"{"type":"image","text":"https://x/y.png"}"#),
            ("[Image]".to_string(), None)
        );
        assert_eq!(
            parse_reply_preview("plain legacy"),
            ("plain legacy".to_string(), None)
        );
        assert_eq!(parse_reply_preview("   "), ("…".to_string(), None));
    }

    #[test]
    fn conversation_tags_become_chat_group_tag() {
        let conversation = Conversation {
            topic_id: "group_1".into(),
            multiple: true,
            members: 3,
            name: "Team".into(),
            tags: Some(vec![restsend_sdk::models::conversation::Tag {
                id: "work".into(),
                tag_type: "group".into(),
                label: "工作".into(),
            }]),
            ..Default::default()
        };
        let chat = conversation_to_chat(&conversation);
        assert_eq!(chat.tag.as_ref().map(|t| t.zh.as_str()), Some("工作"));
        assert_eq!(chat.members, 3);
        let untagged = conversation_to_chat(&Conversation {
            topic_id: "dm".into(),
            ..Default::default()
        });
        assert!(untagged.tag.is_none());
    }

    #[test]
    fn reply_content_becomes_a_clean_quote() {
        let mut content = Content::default();
        content.content_type = "text".into();
        content.text = "reply body".into();
        content.reply = "previous-id".into();
        content.reply_content =
            Some(r#"{"type":"text","text":"original body","senderId":"alice@chat"}"#.into());
        let message = message_from_content(
            "new-id",
            "bob",
            "2026-07-09T10:42:00+08:00",
            &content,
            true,
            None,
        );
        assert_eq!(message.plain_text(Lang::En).as_deref(), Some("reply body"));
        let quote = message.quote.expect("quote");
        assert_eq!(quote.reply_id.as_deref(), Some("previous-id"));
        assert_eq!(quote.sender.zh, "alice");
        assert_eq!(quote.sender.en, "alice");
        assert_eq!(quote.text.zh, "original body");
        assert!(!quote.text.en.contains("senderId"));
    }

    #[test]
    fn bot_markdown_and_interactive_cards_convert_to_ui_models() {
        let mut extra = std::collections::HashMap::new();
        extra.insert("rs.bot.name".to_string(), "Deploy Bot".to_string());
        extra.insert(
            "rs.bot.card".to_string(),
            serde_json::json!({
                "title": "Deploy api v1.2.3",
                "subtitle": "production",
                "markdown": "**Changes**\n- fix login",
                "template": "orange",
                "fields": [{"label":"Service","value":"api"}],
                "actions": [
                    {"id":"approve","label":"Approve","style":"primary","type":"approval","value":"approved"},
                    {"id":"logs","label":"Logs","type":"url","url":"https://example.com/logs"}
                ],
                "footer": "Automation"
            })
            .to_string(),
        );
        extra.insert(
            "rs.bot.action_result".to_string(),
            serde_json::json!({
                "actionId": "approve",
                "label": "Approve",
                "userName": "Alice"
            })
            .to_string(),
        );
        let content = Content {
            content_type: "bot.card".into(),
            text: "Deploy api v1.2.3".into(),
            extra: Some(extra),
            ..Content::default()
        };
        let message = message_from_content(
            "m-bot",
            "bot:deploy",
            "2026-12-24T10:00:00Z",
            &content,
            false,
            None,
        );
        assert_eq!(
            message.sender.as_ref().map(|s| s.zh.as_str()),
            Some("Deploy Bot")
        );
        let MessageKind::BotCard(card) = &message.kind else {
            panic!("expected bot card");
        };
        assert_eq!(card.title.zh, "Deploy api v1.2.3");
        assert_eq!(card.template, BotCardTemplate::Orange);
        assert_eq!(card.fields.len(), 1);
        assert_eq!(card.actions.len(), 2);
        assert_eq!(card.actions[0].value.as_deref(), Some("approved"));
        assert_eq!(
            card.actions[1].url.as_deref(),
            Some("https://example.com/logs")
        );
        assert_eq!(
            card.resolved.as_ref().map(|r| r.zh.as_str()),
            Some("Approve · Alice")
        );
        assert_eq!(preview_of(Some(&content)), "Deploy api v1.2.3");

        let markdown = Content {
            content_type: "markdown".into(),
            text: "# Release checks\n**All good**".into(),
            ..Content::default()
        };
        let message = message_from_content(
            "m-md",
            "bot:deploy",
            "2026-12-24T10:00:00Z",
            &markdown,
            false,
            None,
        );
        assert!(matches!(message.kind, MessageKind::Markdown { .. }));
        assert_eq!(preview_of(Some(&markdown)), "Release checks");
    }

    #[test]
    fn previews_cover_core_content_types() {
        let mut c = Content::default();
        c.content_type = "text".into();
        c.text = "hello".into();
        assert_eq!(preview_of(Some(&c)), "hello");
        c.content_type = "image".into();
        assert_eq!(preview_of(Some(&c)), "[Image]");
        c.content_type = "voice".into();
        assert_eq!(preview_of(Some(&c)), "[Voice]");
        assert_eq!(preview_of(None), "");
    }
}
