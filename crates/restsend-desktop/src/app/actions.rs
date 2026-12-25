use super::*;

impl DesktopApp {
    pub(super) fn downloads_directory(&self) -> std::path::PathBuf {
            platform::resolve_download_dir(&self.download_dir)
        }

    pub(super) fn save_downloaded_file(
            &self,
            source: &std::path::Path,
            name: &str,
        ) -> Result<std::path::PathBuf, String> {
            platform::export_to_directory(&self.downloads_directory(), source, name)
        }

    pub(super) fn publish_demo_or_local(&mut self, _ui: &mut Ui<'_>, sent: &SentMessage) {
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

    pub(super) fn retry_message(&mut self, ui: &mut Ui<'_>, id: &str) {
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

    pub(super) fn submit_current(&mut self, ui: &mut Ui<'_>, draft: &str) {
            let Some(sent) = self.state.send_text(draft) else {
                return;
            };
            self.scroll_to_end = true;
            self.publish_demo_or_local(ui, &sent);
        }

    pub(super) fn toggle_recording(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn cancel_recording(&mut self) {
            self.recorder = None;
        }

    pub(super) fn forward_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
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

    pub(super) fn forward_one(&mut self, ui: &mut Ui<'_>, message: &Message) {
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

    pub(super) fn forward_selected_to(&mut self, ui: &mut Ui<'_>, target_chat_id: &str) {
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

    pub(super) fn cancel_selection(&mut self) {
            self.ui.selecting = false;
            self.ui.selected.clear();
            self.ui.forward_open = false;
        }

    pub(super) fn toggle_select_mode(&mut self) {
            if self.ui.selecting {
                self.cancel_selection();
            } else {
                self.ui.selecting = true;
                self.ui.selected.clear();
                self.ui.forward_open = false;
            }
        }

    pub(super) fn toggle_selected(&mut self, message_id: &str) {
            if let Some(index) = self.ui.selected.iter().position(|id| id == message_id) {
                self.ui.selected.remove(index);
            } else {
                self.ui.selected.push(message_id.to_string());
            }
        }

    pub(super) fn send_voice_file(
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

    pub(super) fn paste_clipboard(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn stop_recording(&mut self, ui: &mut Ui<'_>) {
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

    pub(super) fn request_missing_media(&mut self) {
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

    pub(super) fn handle_attachment_file(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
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

    pub(super) fn handle_file_path(&mut self, _ui: &mut Ui<'_>, path: PathBuf) -> bool {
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

    pub(super) fn handle_image_file(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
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

    pub(super) fn execute_bot_action(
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

    pub(super) fn apply_message_action(&mut self, ui: &mut Ui<'_>, p: &Palette, action: MsgAction) {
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

    pub(super) fn apply_group_action(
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

    pub(super) fn apply_chat_pref(&mut self, ui: &mut Ui<'_>, lang: Lang, action: PrefAction) {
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

    pub(super) fn open_user_profile(&mut self, user_id: &str) {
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

    pub(super) fn clear_chat_local(&mut self, account_id: &str, topic_id: &str) {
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

    pub(super) fn remove_chat_local(&mut self, account_id: &str, topic_id: &str) {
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

    pub(super) fn remove_account_ui(&mut self, index: usize) {
            if self.state.remove_account(index) {
                self.stop_voice();
            }
        }

    pub(super) fn execute_confirm(&mut self, ui: &mut Ui<'_>, action: ConfirmAction) {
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

    pub(super) fn rename_tag_across_chats(&mut self, old: &str, new: &str) {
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

    pub(super) fn delete_tag_across_chats(&mut self, old: &str) {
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
}
