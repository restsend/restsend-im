use super::*;

impl DesktopApp {
    pub(super) fn context_panel(
        &mut self,
        ui: &mut Ui<'_>,
        p: &Palette,
        width: f32,
        compact: bool,
    ) {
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
        let approval_state = self.ui.chat_view.active_approval_state;
        if self.ui.remark_for.as_deref() != Some(chat.id.as_str()) {
            self.ui.remark_for = Some(chat.id.clone());
            self.ui.remark_editing = false;
            self.ui.source_editing = false;
            self.ui.tag_editing = false;
            self.ui.member_search.clear();
            self.ui.remark_input = chat
                .remark
                .as_ref()
                .map(|r| r.get(lang).to_string())
                .unwrap_or_default();
            self.ui.source_input = chat.source.clone();
            self.ui.tag_input = chat
                .tag
                .as_ref()
                .map(|r| r.get(lang).to_string())
                .unwrap_or_default();
        }
        let mut remark_input = self.ui.remark_input.clone();
        let mut source_input = self.ui.source_input.clone();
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
        let mut source_editing = self.ui.source_editing;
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
                                    &mut source_input,
                                    &mut tag_input,
                                    &mut member_search,
                                    &mut remark_editing,
                                    &mut source_editing,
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
        if self.ui.source_input != source_input {
            self.ui.source_input = source_input;
        }
        if self.ui.tag_input != tag_input {
            self.ui.tag_input = tag_input;
        }
        self.ui.remark_editing = remark_editing;
        self.ui.source_editing = source_editing;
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
}

pub(super) fn panel_section_label(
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
pub(super) fn agent_card(
    ui: &mut Ui<'_>,
    approval: Option<ApprovalState>,
    p: &Palette,
    lang: Lang,
) {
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
pub(super) fn context_item(ui: &mut Ui<'_>, icon: IconName, title: &str, meta: &str, p: &Palette) {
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
pub(super) fn privacy_note(ui: &mut Ui<'_>, text: &str, p: &Palette) {
    ui.row().w_fill().gap(7.0).items_start().children(|ui| {
        ui.container(Style::row().pt(2.0)).children(|ui| {
            ui.icon(IconName::Shield)
                .size(13.0)
                .text_color(p.accent_strong);
        });
        ui.text(text).text_size(10.5).text_color(p.muted);
    });
}
pub(super) fn artifacts_list(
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
pub(super) fn activity_list(
    ui: &mut Ui<'_>,
    approval: Option<ApprovalState>,
    p: &Palette,
    lang: Lang,
) {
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
pub(super) fn activity_row(
    ui: &mut Ui<'_>,
    dot: Color,
    time: &str,
    title: &str,
    desc: &str,
    p: &Palette,
) {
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
pub(super) fn preference_toggle(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    on: bool,
    p: &Palette,
) -> bool {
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
pub(super) fn generic_profile(
    ui: &mut Ui<'_>,
    chat: &Chat,
    p: &Palette,
    lang: Lang,
    compact: bool,
    is_demo: bool,
    remark_input: &mut String,
    source_input: &mut String,
    tag_input: &mut String,
    member_search: &mut String,
    remark_editing: &mut bool,
    source_editing: &mut bool,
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
            if *source_editing {
                let resp = ui
                    .text_input(source_input)
                    .placeholder(t(lang, "source_placeholder"))
                    .small()
                    .w_fill()
                    .autofocus()
                    .response();
                if resp.submitted() || resp.lost_focus() {
                    *source_editing = false;
                    *pref_action = Some(PrefAction::SaveSource(chat.id.clone()));
                }
                ui.text(t(lang, "edit_save_hint"))
                    .text_size(9.5)
                    .text_color(p.faint);
            } else {
                let current = source_display_label(&chat.source, lang);
                let placeholder = current.trim().is_empty();
                let shown = if placeholder {
                    t(lang, "source_placeholder").to_string()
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
                        ui.text(t(lang, "source"))
                            .text_size(10.0)
                            .text_color(p.muted);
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
                    *source_editing = true;
                    *source_input = chat.source.clone();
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
pub(super) fn fact_box(ui: &mut Ui<'_>, label: &str, value: &str, p: &Palette) {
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
