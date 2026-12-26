use super::*;

impl DesktopApp {
    pub(super) fn switch_account_ui(&mut self, index: usize) {
        if self.state.switch_account(index) {
            self.scroll_to_end = true;
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.remark_editing = false;
            self.ui.source_editing = false;
            self.ui.tag_editing = false;
            self.ui.account_switcher_open = false;
            self.ui.notice_expanded.clear();
            self.ui.chat_search_open = false;
            self.ui.chat_search.clear();
            self.ui.contact_search.clear();
            self.ui.contacts_loading = false;
            self.ui.contacts_error = None;
            self.ui.contact_edit = None;
            self.ui.contact_edit_busy = false;
            self.ui.contact_edit_error = None;
            self.ui.contact_reason.clear();
            self.ui.contact_pending = false;
            self.ui.contact_privacy_open = false;
            self.ui.contact_privacy_busy = false;
            self.ui.contact_privacy_error = None;
            self.stop_voice();
            self.recorder = None;
            self.ui.search.clear();
            self.open_active_real_if_needed();
            refresh_chat_view(&mut self.ui.chat_view, &self.state);
            self.persist();
        }
    }

    pub(super) fn select_chat_ui(&mut self, chat_id: &str) {
        let previous = self.state.active_chat().map(|c| c.id.clone());
        let changed = previous.as_deref() != Some(chat_id);
        if self.state.select_chat(chat_id) && changed {
            self.ui.list_tab = ListTab::Chats;
            refresh_chat_view(&mut self.ui.chat_view, &self.state);
            self.scroll_to_end = true;
            self.cancel_selection();
            self.ui.remark_for = None;
            self.ui.remark_editing = false;
            self.ui.source_editing = false;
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

    pub(super) fn account_rail(&mut self, ui: &mut Ui<'_>, p: &Palette, width: f32) {
        let lang = self.state.lang;
        let mut switch_to = None;
        let mut add_account = false;
        let mut toggle_theme = false;
        let mut open_settings = false;
        let theme = self.state.theme;
        let accounts = &self.state.accounts;
        let active_account_index = self.state.active_account;
        let account_unread = &self.ui.chat_view.account_unread;
        let account_pending = &self.ui.chat_view.account_pending;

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

                    for (idx, account) in accounts.iter().enumerate() {
                        let active = idx == active_account_index;
                        let unread = account_unread
                            .get(idx)
                            .copied()
                            .unwrap_or_else(|| account.unread_total());
                        let pending = account_pending
                            .get(idx)
                            .copied()
                            .unwrap_or_else(|| account.pending_total());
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
}
