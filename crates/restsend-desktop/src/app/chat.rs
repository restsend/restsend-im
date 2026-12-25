use super::*;

impl DesktopApp {
    pub(super) fn chat_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) {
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
                                    if result_sent || clicked_send {
                                        submit = true;
                                    }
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
