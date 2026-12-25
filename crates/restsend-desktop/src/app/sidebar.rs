use super::*;

impl DesktopApp {
    pub(super) fn filter_sidebar(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) {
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
