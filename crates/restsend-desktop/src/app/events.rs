use super::*;

impl DesktopApp {
    pub(super) fn handle_backend_event(&mut self, event: BackendEvent) {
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
            BackendEvent::TopicMembers { topic_id, members } => {
                self.ui.members_loading.remove(&topic_id);
                self.ui.member_lists.insert(topic_id, members);
            }
            BackendEvent::TopicNotice { topic_id, notice } => match notice {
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
                    if let Ok(bytes) = read_image_file(&path) {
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
            BackendEvent::DownloadFailed { message_id, reason } => {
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
            BackendEvent::GroupKnocks { topic_id, knocks } => {
                self.ui.knocks_loading.remove(&topic_id);
                self.ui.knocks.insert(topic_id, knocks);
            }
            BackendEvent::TopicLookup {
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
                self.ui.source_editing = false;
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
                self.ui.list_tab = ListTab::Chats;
                self.ui.contact_edit = None;
                self.ui.contact_edit_error = None;
                if self.state.active_account().id == account_id {
                    let _ = self.state.select_chat(&chat_id);
                    self.cancel_selection();
                    self.ui.remark_for = None;
                    self.ui.source_editing = false;
                    self.ui.tag_editing = false;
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
                user_id,
                profile,
                error,
            } => {
                self.ui.contact_busy = false;
                self.ui.contact_query = user_id;
                self.ui.contact_pending = false;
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
                account_id,
                user_id,
                contact,
                is_contact,
                error,
            } => {
                self.ui.contact_busy = false;
                self.ui.contact_edit_busy = false;
                let editing_this = self
                    .ui
                    .contact_edit
                    .as_ref()
                    .is_some_and(|edit| edit.user_id == user_id);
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
                    if editing_this {
                        self.ui.contact_edit_error = Some(message.clone());
                    }
                    self.toast_later(message, IconName::Info);
                } else {
                    self.ui.contact_error = None;
                    if let Some(contact) = contact {
                        if let Some(account) = self
                            .state
                            .accounts
                            .iter_mut()
                            .find(|account| account.id == account_id)
                        {
                            if account.contacts_loaded {
                                account.apply_contact(contact.clone());
                            }
                        }
                        if let Some(result) = self.ui.contact_result.as_mut() {
                            if result.user_id == user_id {
                                result.is_contact = contact.is_contact;
                                result.remark = contact.remark.clone();
                            }
                        }
                        if editing_this {
                            self.ui.contact_edit = None;
                            self.ui.contact_edit_error = None;
                            self.toast_later(t(lang, "contact_edit_saved"), IconName::Check);
                        } else if self
                            .ui
                            .contact_result
                            .as_ref()
                            .is_some_and(|result| result.user_id == user_id)
                        {
                            self.toast_later(
                                t(
                                    lang,
                                    if contact.is_contact {
                                        "contact_added"
                                    } else {
                                        "contact_removed"
                                    },
                                ),
                                IconName::Check,
                            );
                        } else {
                            self.toast_later(
                                t(
                                    lang,
                                    if contact.is_contact {
                                        "contact_edit_saved"
                                    } else {
                                        "contact_removed"
                                    },
                                ),
                                IconName::Check,
                            );
                        }
                    } else {
                        self.ui.contact_error = None;
                        let _ = is_contact;
                    }
                }
            }
            BackendEvent::ContactsLoaded {
                account_id,
                contacts,
                total,
                offset,
                append,
                error,
            } => {
                self.ui.contacts_loading = false;
                if let Some(error) = error {
                    self.ui.contacts_error = Some(error);
                    return;
                }
                self.ui.contacts_error = None;
                if let Some(account) = self
                    .state
                    .accounts
                    .iter_mut()
                    .find(|account| account.id == account_id)
                {
                    if append && offset > 0 {
                        for contact in contacts {
                            account.apply_contact(contact);
                        }
                        account.contacts_total = total.max(account.contacts.len() as u64);
                        account.contacts_loaded = true;
                        account.sort_contacts();
                    } else {
                        account.replace_contacts(contacts, total);
                    }
                }
            }
            BackendEvent::ContactRequestsLoaded {
                account_id,
                incoming,
                outgoing,
                error,
            } => {
                if let Some(error) = error {
                    self.ui.contacts_error = Some(error);
                    return;
                }
                if let Some(account) = self
                    .state
                    .accounts
                    .iter_mut()
                    .find(|account| account.id == account_id)
                {
                    account.replace_contact_requests(incoming, outgoing);
                }
            }
            BackendEvent::ContactSettingsLoaded {
                account_id,
                settings,
                error,
            } => {
                let saving = self.ui.contact_privacy_busy;
                self.ui.contact_privacy_busy = false;
                if let Some(error) = error {
                    let message = error;
                    self.ui.contact_privacy_error = Some(message.clone());
                    self.toast_later(
                        format!("{}: {message}", t(lang, "contact_privacy")),
                        IconName::Info,
                    );
                } else {
                    self.ui.contact_privacy_error = None;
                    self.ui.contact_privacy_allow = settings.allow_add_contact;
                    self.ui.contact_privacy_approval = settings.require_contact_approval;
                    if let Some(account) = self
                        .state
                        .accounts
                        .iter_mut()
                        .find(|account| account.id == account_id)
                    {
                        account.contact_privacy = settings;
                        account.contact_privacy_loaded = true;
                    }
                    if saving {
                        self.ui.contact_privacy_open = false;
                        self.toast_later(t(lang, "contact_privacy_saved"), IconName::Check);
                    }
                }
            }
            BackendEvent::ContactAdded {
                account_id,
                user_id,
                status,
                contact,
                request,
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
                    self.ui.contact_pending = false;
                    self.toast_later(message, IconName::Info);
                } else {
                    self.ui.contact_error = None;
                    let pending = status == "pending";
                    self.ui.contact_pending = pending;
                    if let Some(account) = self
                        .state
                        .accounts
                        .iter_mut()
                        .find(|account| account.id == account_id)
                    {
                        if let Some(contact) = contact.clone() {
                            if account.contacts_loaded {
                                account.apply_contact(contact.clone());
                            }
                        }
                        if let Some(request) = request {
                            account.add_contact_request(request);
                        }
                    }
                    if let Some(result) = self.ui.contact_result.as_mut() {
                        if result.user_id == user_id {
                            result.is_contact = if pending {
                                result.is_contact
                            } else {
                                contact.as_ref().is_some_and(|contact| contact.is_contact)
                            };
                            if let Some(contact) = &contact {
                                result.remark = contact.remark.clone();
                            }
                        }
                    }
                    self.toast_later(
                        t(
                            lang,
                            if pending {
                                "contact_request_sent"
                            } else {
                                "contact_added"
                            },
                        ),
                        IconName::Check,
                    );
                }
            }
            BackendEvent::ContactRequestUpdated {
                account_id,
                request_id,
                request,
                error,
            } => {
                self.ui.contact_busy = false;
                if let Some(error) = error {
                    self.toast_later(
                        format!("{}: {error}", t(lang, "contact_request_failed")),
                        IconName::Info,
                    );
                    return;
                }
                if let Some(request) = request {
                    let accepted = request.status == "accepted";
                    let cancelled = request.status == "cancelled";
                    if let Some(account) = self
                        .state
                        .accounts
                        .iter_mut()
                        .find(|account| account.id == account_id)
                    {
                        account.remove_contact_request(&request_id);
                    }
                    self.toast_later(
                        t(
                            lang,
                            if accepted {
                                "contact_request_approved"
                            } else if cancelled {
                                "contact_request_cancelled"
                            } else {
                                "contact_request_rejected"
                            },
                        ),
                        IconName::Check,
                    );
                    if accepted {
                        if let Some(service) = &self.service {
                            service.list_contacts(&account_id, 0, 200, "");
                            service.list_contact_requests(&account_id);
                        }
                    }
                } else {
                    if let Some(account) = self
                        .state
                        .accounts
                        .iter_mut()
                        .find(|account| account.id == account_id)
                    {
                        account.remove_contact_request(&request_id);
                    }
                }
            }
            BackendEvent::TopicSettings { topic_id, settings } => {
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
            BackendEvent::LinkPreview {
                url,
                preview,
                error,
            } => {
                let result = match preview {
                    Some(preview) => Ok(preview),
                    None => Err(error.unwrap_or_else(|| "preview failed".into())),
                };
                self.ui.preview.link.finish(&url, result);
            }
            BackendEvent::OperationFailed { message } => {
                self.ui.join_busy = false;
                self.ui.contact_busy = false;
                self.ui.profile_updating = false;
                self.toast_later(message, IconName::Info);
            }
        }
    }

    pub(super) fn trigger_notification_sound(&mut self) {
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

    pub(super) fn maybe_auto_update_check(&mut self) {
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

    pub(super) fn maybe_auto_sso(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn start_sso_login(&mut self, ui: &mut Ui<'_>, endpoint: &str) {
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

    pub(super) fn handle_oauth_callback(&mut self, _ui: &mut Ui<'_>, url: &str) {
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

    pub(super) fn process_pending_urls(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn execute_pending_chat_action(&mut self, ui: &mut Ui<'_>) {
        let Some((chat_id, kind)) = self.ui.pending_chat_action.take() else {
            return;
        };
        self.run_chat_target_action(ui, &chat_id, kind);
    }

    pub(super) fn execute_url_action(&mut self, ui: &mut Ui<'_>, action: UrlAction) {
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

    pub(super) fn find_account_index(&self, query: &str) -> Option<usize> {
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

    pub(super) fn find_chat_for_url_target(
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

    pub(super) fn execute_chat_url_action(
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

    pub(super) fn run_chat_target_action(
        &mut self,
        ui: &mut Ui<'_>,
        chat_id: &str,
        kind: PendingDirectKind,
    ) {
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

    pub(super) fn apply_real_logs(
        &mut self,
        account_id: &str,
        topic_id: &str,
        messages: Vec<Message>,
    ) {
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
            if let Ok(bytes) = read_image_file(&path) {
                if let Ok(bitmap) = decode_bitmap(&bytes) {
                    self.ui.insert_image(id, bitmap);
                }
            }
        }
    }

    pub(super) fn apply_incoming(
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
                    source: String::new(),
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

    pub(super) fn zero_active_unread(&mut self) {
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

    pub(super) fn open_active_real_if_needed(&mut self) {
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

    pub(super) fn sync_visuals(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn finish_voice(&mut self) {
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

    pub(super) fn stop_voice(&mut self) {
        self.ui.voice.stop();
    }
}
