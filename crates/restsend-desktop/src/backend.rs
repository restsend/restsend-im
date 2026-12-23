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
    SyncConversationsCallback,
};
use restsend_sdk::client::Client;
use restsend_sdk::models::{
    AuthInfo, ChatLog, ChatLogStatus, Content, Conversation, GetChatLogsResult,
};
use restsend_sdk::request::ChatRequest;
use restsend_sdk::services::auth;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::i18n::Lang;
use crate::model::*;
use crate::platform;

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
        account_id: String,
        topic_id: String,
        members: Vec<GroupMember>,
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
        account_id: String,
        topic_id: String,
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
    ImageSent {
        account_id: String,
        local_id: String,
    },
    OperationFailed {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub enum GroupAction {
    LoadMembers,
    AddMember(String),
    RemoveMember(String),
    AddAdmin(String),
    RemoveAdmin(String),
    TransferOwner(String),
    Leave,
    Dismiss,
    Rename(String),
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
    MarkRead {
        account_id: String,
        topic_id: String,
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

    pub fn mark_read(&self, account_id: &str, topic_id: &str) {
        self.send(Command::MarkRead {
            account_id: account_id.into(),
            topic_id: topic_id.into(),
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
                let result = client
                    .sync_chat_logs_quick(
                        topic_id.clone(),
                        None,
                        40,
                        Box::new(LogsCallback {
                            account_id: account_id.clone(),
                            topic_id: topic_id.clone(),
                            current_user: current_user.clone(),
                            emitter: emitter.clone(),
                        }),
                        Some(true),
                    )
                    .await;
                let _ = result;
                // Cached pages make reopening a conversation instant and work offline;
                // the network sync below then refreshes the window.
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
                let topic_client = client.clone();
                let topic_for_info = topic_id.clone();
                let account_for_info = account_id.clone();
                let em_info = emitter.clone();
                handle.spawn(async move {
                    if let Ok(topic) = topic_client.get_topic(topic_for_info.clone()).await {
                        if !topic.name.trim().is_empty() {
                            em_info.emit(BackendEvent::TopicInfo {
                                account_id: account_for_info,
                                topic_id: topic_for_info,
                                name: topic.name,
                                members: topic.members,
                            });
                        }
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
                    match client
                        .do_send_text(topic_id, text, None, reply_id, Some(callback))
                        .await
                    {
                        Ok(chat_id) => em.emit(BackendEvent::SendAccepted {
                            account_id: account,
                            local_id,
                            chat_id,
                        }),
                        Err(error) => em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        }),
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
                    match client
                        .do_send_image(topic_id, attachment, None, reply_id, Some(callback))
                        .await
                    {
                        Ok(chat_id) => em.emit(BackendEvent::SendAccepted {
                            account_id: account,
                            local_id,
                            chat_id,
                        }),
                        Err(error) => em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        }),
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
                    match client
                        .do_send_file(topic_id, attachment, None, false, reply_id, Some(callback))
                        .await
                    {
                        Ok(chat_id) => em.emit(BackendEvent::SendAccepted {
                            account_id: account,
                            local_id,
                            chat_id,
                        }),
                        Err(error) => em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        }),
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
                        account_id,
                        topic_id,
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
                            account_id,
                            topic_id,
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
                    match client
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
                        Ok(chat_id) => em.emit(BackendEvent::SendAccepted {
                            account_id: account,
                            local_id,
                            chat_id,
                        }),
                        Err(error) => em.emit(BackendEvent::SendFailed {
                            account_id: account,
                            local_id,
                            reason: error.to_string(),
                        }),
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
            Command::MarkRead {
                account_id,
                topic_id,
            } => {
                if let Some(session) = sessions.get(&account_id) {
                    let client = session.client.clone();
                    handle.spawn(async move {
                        let _ = client.do_read(topic_id).await;
                    });
                }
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
                                Ok(members) => em.emit(BackendEvent::TopicMembers {
                                    account_id,
                                    topic_id,
                                    members,
                                }),
                                Err(error) => em.emit(BackendEvent::OperationFailed {
                                    message: error.to_string(),
                                }),
                            }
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
                        GroupAction::Rename(name) => {
                            run_group_action::<()>(
                                &em,
                                &account_id,
                                &topic_id,
                                "rename",
                                Some(name.clone()),
                                async {
                                    client
                                        .update_topic(topic_id.clone(), Some(name), None, None)
                                        .await
                                },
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
        self.emitter.emit(BackendEvent::Conversations {
            account_id: self.account_id.clone(),
            chats: Vec::new(),
        });
        let _ = conversation_id;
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
            account_id: self.account_id.clone(),
            topic_id: self.topic_id.clone(),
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
        let rest = &raw[pos + 1..];
        if rest.len() >= 5 {
            let candidate = &rest[..5];
            if candidate.as_bytes()[2] == b':' {
                return candidate.to_string();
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
        "image" => "[Image]".to_string(),
        "voice" => "[Voice]".to_string(),
        "video" => "[Video]".to_string(),
        "file" => "[File]".to_string(),
        "recall" | "recalled" => "Message recalled".to_string(),
        _ => content.text.clone(),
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
    let name = sender_id.split('@').next().unwrap_or(sender_id).to_string();
    let sender = if mine { None } else { Some(L::same(name)) };
    let reply_from_core = if !content.reply.is_empty() {
        Some(Quote {
            sender: l("引用", "Quoted"),
            text: L::same(
                if content.reply_content.as_deref().unwrap_or("").is_empty() {
                    "…".to_string()
                } else {
                    content.reply_content.clone().unwrap_or_default()
                },
            ),
            reply_id: Some(content.reply.clone()),
        })
    } else {
        None
    };
    let kind = match ctype {
        "text" | "link" | "location" | "invite" => MessageKind::Text {
            text: L::same(content.text.clone()),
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
        let mut msg = chat_log_to_message(&own, Some("ada"), 0).unwrap();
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
