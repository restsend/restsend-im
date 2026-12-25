use super::*;

impl DesktopApp {
    pub(super) fn chat_list_pane(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32, compact: bool) -> bool {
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

    pub(super) fn collapsed_list_rail(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) -> bool {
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
