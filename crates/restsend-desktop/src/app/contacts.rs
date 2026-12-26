use super::*;

impl DesktopApp {
    pub(super) fn ensure_contacts_loaded(&mut self) {
        let Some(account) = self.state.accounts.get(self.state.active_account) else {
            return;
        };
        if account.real.is_none() || !matches!(account.status, AccountStatus::Online) {
            return;
        }
        let account_id = account.id.clone();
        let need_contacts = !account.contacts_loaded && !self.ui.contacts_loading;
        let need_requests = !account.contact_requests_loaded;
        let need_settings = !account.contact_privacy_loaded;
        if !need_contacts && !need_requests && !need_settings {
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        if need_contacts {
            self.ui.contacts_loading = true;
            self.ui.contacts_error = None;
            service.list_contacts(&account_id, 0, 200, "");
        }
        if need_requests {
            service.list_contact_requests(&account_id);
        }
        if need_settings {
            service.load_contact_settings(&account_id);
        }
    }

    pub(super) fn reload_contacts(&mut self) {
        let Some(account) = self.state.accounts.get(self.state.active_account) else {
            return;
        };
        if account.real.is_none() {
            return;
        }
        if !matches!(account.status, AccountStatus::Online) {
            self.ui.contacts_error = Some(t(self.state.lang, "network_offline").to_string());
            return;
        }
        let account_id = account.id.clone();
        let Some(service) = &self.service else {
            return;
        };
        self.ui.contacts_loading = true;
        self.ui.contacts_error = None;
        service.list_contacts(&account_id, 0, 200, "");
        service.list_contact_requests(&account_id);
        service.load_contact_settings(&account_id);
    }

    pub(super) fn open_contact_privacy_modal(&mut self) {
        let account = self.state.active_account();
        self.ui.contact_privacy_allow = account.contact_privacy.allow_add_contact;
        self.ui.contact_privacy_approval = account.contact_privacy.require_contact_approval;
        self.ui.contact_privacy_error = None;
        self.ui.contact_privacy_busy = false;
        self.ui.contact_privacy_open = true;
        if account.real.is_some()
            && !account.contact_privacy_loaded
            && matches!(account.status, AccountStatus::Online)
        {
            let account_id = account.id.clone();
            if let Some(service) = &self.service {
                service.load_contact_settings(&account_id);
            }
        }
    }

    pub(super) fn toggle_contact_star(&mut self, account_id: &str, user_id: &str, value: bool) {
        let is_real = self
            .state
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .is_some_and(|account| account.real.is_some());
        if is_real {
            if let Some(service) = &self.service {
                service.update_contact(account_id, user_id, None, Some(value), None, None, None);
            }
        } else if let Some(account) = self
            .state
            .accounts
            .iter_mut()
            .find(|account| account.id == account_id)
        {
            if account.patch_contact(user_id, Some(value), None, None, None) {
                self.toast_later(
                    t(self.state.lang, "contact_edit_saved"),
                    IconName::Check,
                );
            }
        }
    }

    pub(super) fn toggle_contact_block(&mut self, account_id: &str, user_id: &str, value: bool) {
        let is_real = self
            .state
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .is_some_and(|account| account.real.is_some());
        if is_real {
            if let Some(service) = &self.service {
                service.update_contact(account_id, user_id, None, None, Some(value), None, None);
            }
        } else if let Some(account) = self
            .state
            .accounts
            .iter_mut()
            .find(|account| account.id == account_id)
        {
            if account.patch_contact(user_id, None, Some(value), None, None) {
                self.toast_later(
                    t(self.state.lang, "contact_edit_saved"),
                    IconName::Check,
                );
            }
        }
    }

    pub(super) fn remove_contact_local(&mut self, account_id: &str, user_id: &str) {
        if let Some(account) = self
            .state
            .accounts
            .iter_mut()
            .find(|account| account.id == account_id)
        {
            let previous = account.contacts.len();
            account
                .contacts
                .retain(|contact| contact.user_id != user_id);
            if account.contacts.len() < previous {
                account.contacts_total = account.contacts_total.saturating_sub(1);
            }
        }
        self.ui.contact_busy = false;
        self.toast_later(t(self.state.lang, "contact_removed"), IconName::Check);
    }

    pub(super) fn start_contact_chat(&mut self, account_id: &str, user_id: &str) {
        let Some((is_real, _)) = self
            .state
            .accounts
            .iter()
            .find(|account| account.id == account_id)
            .map(|account| (account.real.is_some(), account.demo))
        else {
            return;
        };
        self.ui.list_tab = ListTab::Chats;
        self.ui.contact_edit = None;
        self.ui.contact_edit_error = None;
        if is_real {
            if let Some(service) = &self.service {
                service.open_direct_chat(account_id, user_id);
            }
            return;
        }
        // Demo/local account: open an existing direct chat or create a local one.
        let chat_id = {
            let Some(account) = self
                .state
                .accounts
                .iter_mut()
                .find(|account| account.id == account_id)
            else {
                return;
            };
            if let Some(existing) = account
                .chats
                .iter()
                .find(|chat| chat.id == user_id || chat.topic_id == user_id)
            {
                existing.id.clone()
            } else {
                let contact = account.contact(user_id).cloned();
                let name = contact
                    .as_ref()
                    .map(|contact| contact.display_name().to_string())
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| user_id.to_string());
                let hue = Hue::from_seed(user_id);
                account.chats.insert(
                    0,
                    Chat {
                        id: user_id.to_string(),
                        topic_id: user_id.to_string(),
                        name: L::same(name.clone()),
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
                        source: contact
                            .as_ref()
                            .map(|contact| contact.source.clone())
                            .unwrap_or_default(),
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
                account.touch_view();
                user_id.to_string()
            }
        };
        let _ = self.state.select_chat(&chat_id);
        self.scroll_to_end = true;
        self.cancel_selection();
        self.ui.remark_for = None;
        self.ui.remark_editing = false;
        self.ui.source_editing = false;
        self.ui.tag_editing = false;
        refresh_chat_view(&mut self.ui.chat_view, &self.state);
    }

    pub(super) fn contacts_list_pane(
        &mut self,
        ui: &mut Ui<'_>,
        p: &Palette,
        width: f32,
        compact: bool,
    ) -> bool {
        let lang = self.state.lang;
        let active_account_id = self.state.active_account().id.clone();
        let Some(account) = self.state.accounts.get(self.state.active_account) else {
            return false;
        };
        let contacts = &account.contacts;
        let contact_count = account.contacts_total.max(contacts.len() as u64).min(u32::MAX as u64)
            as u32;
        let chat_count = account.chats.len() as u32;
        let incoming = &account.incoming_contact_requests;
        let outgoing = &account.outgoing_contact_requests;
        let is_real = account.real.is_some();
        let loading = self.ui.contacts_loading;
        let error = self.ui.contacts_error.clone();
        let mut search = self.ui.contact_search.clone();
        let mut switch_tab: Option<ListTab> = None;
        let mut collapse_requested = false;
        let mut add_clicked = false;
        let mut refresh_clicked = false;
        let mut privacy_clicked = false;
        let mut start_chat: Option<String> = None;
        let mut menu_action: Option<(String, ContactMenuAction)> = None;
        let mut approve_request: Option<String> = None;
        let mut reject_request: Option<String> = None;
        let mut cancel_request: Option<String> = None;

        ui.column()
            .w(width)
            .h_fill()
            .bg(p.surface)
            .gap(0.0)
            .children(|ui| {
                if let Some(tab) =
                    list_tab_bar(ui, p, lang, ListTab::Contacts, chat_count, contact_count)
                {
                    switch_tab = Some(tab);
                }
                ui.column()
                    .w_fill()
                    .px(18.0)
                    .pt(10.0)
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
                                    ui.text(t(lang, "contacts"))
                                        .text_size(22.0)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.ink);
                                    ui.container(
                                        Style::row()
                                            .h(20.0)
                                            .px(7.0)
                                            .items_center()
                                            .bg(p.surface2)
                                            .rounded(99.0),
                                    )
                                    .children(|ui| {
                                        ui.text(contact_count)
                                            .text_size(10.0)
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.muted)
                                            .tabular_nums(true);
                                    });
                                });
                                ui.row().gap(2.0).items_center().children(|ui| {
                                    if icon_tip_button(
                                        ui,
                                        IconName::Shield,
                                        t(lang, "contact_privacy"),
                                        p,
                                    ) {
                                        privacy_clicked = true;
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::UserPlus,
                                        t(lang, "add_contact"),
                                        p,
                                    ) {
                                        add_clicked = true;
                                    }
                                    if icon_tip_button(
                                        ui,
                                        IconName::Cloud,
                                        t(lang, "contacts_refresh"),
                                        p,
                                    ) {
                                        refresh_clicked = true;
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
                    ui.text_input(&mut search)
                        .placeholder(t(lang, "contact_tab_search"))
                        .unframed()
                        .w_fill();
                });

                if loading && contacts.is_empty() {
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .justify_center()
                        .gap(10.0)
                        .children(|ui| {
                            ui.spinner().size(20.0);
                            ui.text(t(lang, "contacts_loading"))
                                .text_size(12.0)
                                .text_color(p.muted);
                        });
                } else if let Some(error) = error {
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .justify_center()
                        .gap(8.0)
                        .px(24.0)
                        .children(|ui| {
                            ui.icon(IconName::Alert).size(22.0).text_color(p.danger);
                            ui.text(format!("{}: {error}", t(lang, "contacts_load_failed")))
                                .text_size(12.0)
                                .text_color(p.danger)
                                .text_align(cpui::Align::Center);
                            if ui
                                .button(t(lang, "contacts_refresh"))
                                .outline()
                                .small()
                                .clicked()
                            {
                                refresh_clicked = true;
                            }
                        });
                } else {
                    if !incoming.is_empty() {
                        ui.column()
                            .w_fill()
                            .px(12.0)
                            .pb(6.0)
                            .gap(6.0)
                            .children(|ui| {
                                ui.row()
                                    .w_fill()
                                    .items_center()
                                    .justify_between()
                                    .children(|ui| {
                                        ui.text(t(lang, "contact_requests_section"))
                                            .text_size(10.5)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.muted);
                                        ui.text(incoming.len())
                                            .text_size(10.0)
                                            .text_color(p.muted)
                                            .tabular_nums(true);
                                    });
                                for request in incoming.iter().take(4) {
                                    let display = request.from_name().to_string();
                                    let hue = Hue::from_seed(&request.from_user_id);
                                    let avatar = Avatar::Initials {
                                        initials: L::same(first_letter(&display)),
                                        hue,
                                    };
                                    ui.container(
                                        Style::column()
                                            .w_fill()
                                            .p(9.0)
                                            .gap(6.0)
                                            .bg(p.paper)
                                            .border(1.0, p.amber_line)
                                            .rounded(11.0),
                                    )
                                    .children(|ui| {
                                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                            draw_avatar(ui, &avatar, 32.0, p.paper, p);
                                            ui.column().w_fill().gap(1.0).children(|ui| {
                                                ui.text(&display)
                                                    .text_size(12.0)
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.ink)
                                                    .truncate();
                                                ui.text(&request.from_user_id)
                                                    .text_size(10.0)
                                                    .text_color(p.muted)
                                                    .truncate();
                                            });
                                        });
                                        ui.text(&request.reason)
                                            .text_size(11.0)
                                            .text_color(p.ink2);
                                        ui.row()
                                            .w_fill()
                                            .items_center()
                                            .justify_end()
                                            .gap(6.0)
                                            .children(|ui| {
                                                if ui
                                                    .button(t(lang, "contact_request_reject"))
                                                    .ghost()
                                                    .small()
                                                    .clicked()
                                                {
                                                    reject_request = Some(request.id.clone());
                                                }
                                                if ui
                                                    .button(t(lang, "contact_request_approve"))
                                                    .primary()
                                                    .small()
                                                    .clicked()
                                                {
                                                    approve_request = Some(request.id.clone());
                                                }
                                            });
                                    });
                                }
                                if incoming.len() > 4 {
                                    ui.text(format!("+{}", incoming.len() - 4))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                }
                            });
                    }
                    if !outgoing.is_empty() {
                        ui.column()
                            .w_fill()
                            .px(12.0)
                            .pb(6.0)
                            .gap(3.0)
                            .children(|ui| {
                                ui.text(t(lang, "contact_outgoing_section"))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.muted);
                                for request in outgoing.iter().take(3) {
                                    let detail = if request.reason.trim().is_empty() {
                                        request.to_name.clone()
                                    } else {
                                        format!(
                                            "{} · {}",
                                            request.to_name,
                                            request.reason.trim()
                                        )
                                    };
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .px(8.0)
                                            .py(5.0)
                                            .gap(6.0)
                                            .items_center()
                                            .bg(p.surface2)
                                            .rounded(8.0),
                                    )
                                    .children(|ui| {
                                        ui.icon(IconName::User)
                                            .size(12.0)
                                            .text_color(p.muted);
                                        ui.text(detail)
                                            .text_size(10.5)
                                            .text_color(p.ink2)
                                            .w_fill()
                                            .truncate();
                                        if ui
                                            .button(t(lang, "contact_request_cancel"))
                                            .link()
                                            .small()
                                            .clicked()
                                        {
                                            cancel_request = Some(request.id.clone());
                                        }
                                    });
                                }
                            });
                    }
                    if contacts.is_empty() {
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
                                ui.icon(IconName::UserPlus).size(20.0).text_color(p.faint);
                            });
                            ui.text(t(lang, "contacts_empty_title"))
                                .text_size(14.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink);
                            ui.text(t(lang, "contacts_empty_desc"))
                                .text_size(12.0)
                                .text_color(p.muted)
                                .text_align(cpui::Align::Center);
                            if ui
                                .button(t(lang, "add_contact"))
                                .primary()
                                .small()
                                .clicked()
                            {
                                add_clicked = true;
                            }
                        });
                } else {
                    let needle = search.trim().to_lowercase();
                    let filtered: Vec<usize> = contacts
                        .iter()
                        .enumerate()
                        .filter(|(_, contact)| {
                            if needle.is_empty() {
                                return true;
                            }
                            contact
                                .display_name()
                                .to_lowercase()
                                .contains(&needle)
                                || contact.name.to_lowercase().contains(&needle)
                                || contact.user_id.to_lowercase().contains(&needle)
                                || contact.remark.to_lowercase().contains(&needle)
                                || contact.source.to_lowercase().contains(&needle)
                                || source_display_label(&contact.source, Lang::Zh)
                                    .to_lowercase()
                                    .contains(&needle)
                                || source_display_label(&contact.source, Lang::En)
                                    .to_lowercase()
                                    .contains(&needle)
                        })
                        .map(|(index, _)| index)
                        .collect();
                    if filtered.is_empty() {
                        ui.column()
                            .w_fill()
                            .h_fill()
                            .items_center()
                            .justify_center()
                            .children(|ui| {
                                ui.text(t(lang, "contact_no_match"))
                                    .text_size(12.0)
                                    .text_color(p.muted);
                            });
                    } else {
                        ui.list(filtered.len())
                            .estimated_row_height(64.0)
                            .fill()
                            .row_key(|row| contacts[filtered[row]].user_id.as_str())
                            .show(|ui, row| {
                                let contact = &contacts[filtered[row]];
                                let display = contact.display_name().to_string();
                                let hue = Hue::from_seed(&contact.user_id);
                                let avatar = Avatar::Initials {
                                    initials: L::same(first_letter(&display)),
                                    hue,
                                };
                                let mut more_clicked = false;
                                ui.container(Style::row().w_fill().px(8.0).py(2.0))
                                    .children(|ui| {
                                        let (_, resp) = ui
                                            .container(
                                                Style::row()
                                                    .w_fill()
                                                    .px(10.0)
                                                    .py(7.0)
                                                    .gap(10.0)
                                                    .items_center()
                                                    .bg(p.surface)
                                                    .rounded(11.0),
                                            )
                                            .children_with_response(|ui| {
                                                draw_avatar(ui, &avatar, 40.0, p.surface, p);
                                                ui.column().w_fill().gap(2.0).children(|ui| {
                                                    ui.row()
                                                        .w_fill()
                                                        .items_center()
                                                        .gap(5.0)
                                                        .children(|ui| {
                                                            ui.text(&display)
                                                                .text_size(12.5)
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(p.ink)
                                                                .w_fill()
                                                                .truncate();
                                                            if contact.is_star {
                                                                ui.icon(IconName::Star)
                                                                    .size(13.0)
                                                                    .text_color(p.amber_ink);
                                                            }
                                                            if contact.is_blocked {
                                                                ui.container(
                                                                    Style::row()
                                                                        .h(18.0)
                                                                        .px(6.0)
                                                                        .items_center()
                                                                        .bg(p.danger.alpha(0.14))
                                                                        .rounded(6.0),
                                                                )
                                                                .children(|ui| {
                                                                    ui.text(t(lang, "contact_blocked"))
                                                                        .text_size(9.0)
                                                                        .font_weight(FontWeight::SEMIBOLD)
                                                                        .text_color(p.danger);
                                                                });
                                                            }
                                                        });
                                                    let meta = if !contact.remark.trim().is_empty()
                                                        && !contact.name.trim().is_empty()
                                                    {
                                                        contact.name.clone()
                                                    } else {
                                                        contact.user_id.clone()
                                                    };
                                                    ui.row()
                                                        .w_fill()
                                                        .items_center()
                                                        .gap(5.0)
                                                        .children(|ui| {
                                                            ui.text(meta)
                                                                .text_size(10.5)
                                                                .text_color(p.muted)
                                                                .w_fill()
                                                                .truncate();
                                                            if !contact.source.trim().is_empty() {
                                                                source_pill(
                                                                    ui,
                                                                    &contact.source,
                                                                    lang,
                                                                    p,
                                                                );
                                                            }
                                                        });
                                                });
                                                if mini_icon_button(
                                                    ui,
                                                    IconName::MessageSquare,
                                                    t(lang, "start_chat"),
                                                    p,
                                                    false,
                                                ) {
                                                    start_chat =
                                                        Some(contact.user_id.clone());
                                                }
                                                let (_, more) = ui
                                                    .container(
                                                        Style::row()
                                                            .size(22.0, 22.0)
                                                            .items_center()
                                                            .justify_center()
                                                            .rounded(7.0),
                                                    )
                                                    .children_with_response(|ui| {
                                                        ui.icon(IconName::More)
                                                            .size(14.0)
                                                            .text_color(p.faint);
                                                    });
                                                if more.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                if more.clicked() {
                                                    more_clicked = true;
                                                }
                                                if let Some(Some(action)) = ui
                                                    .dropdown_menu(&more)
                                                    .align(cpui::Align::End)
                                                    .children(|ui| {
                                                        contact_menu_items(
                                                            ui, lang, contact, p,
                                                        )
                                                    })
                                                {
                                                    menu_action = Some((
                                                        contact.user_id.clone(),
                                                        action,
                                                    ));
                                                    more_clicked = true;
                                                }
                                            });
                                        if resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if resp.clicked() && !more_clicked {
                                            start_chat = Some(contact.user_id.clone());
                                        }
                                    });
                            });
                    }
                }
            }
            });

        self.ui.contact_search = search;
        if let Some(tab) = switch_tab {
            self.ui.list_tab = tab;
        }
        if add_clicked {
            self.ui.contacts_open = true;
            self.ui.profile_mode = false;
            self.ui.contact_query.clear();
            self.ui.contact_result = None;
            self.ui.contact_error = None;
            self.ui.contact_busy = false;
            self.ui.contact_reason.clear();
            self.ui.contact_pending = false;
        }
        if refresh_clicked {
            self.reload_contacts();
        }
        if privacy_clicked {
            self.open_contact_privacy_modal();
        }
        let is_real_account = self
            .state
            .accounts
            .iter()
            .find(|account| account.id == active_account_id)
            .is_some_and(|account| account.real.is_some());
        if let Some(request_id) = approve_request {
            if is_real_account {
                self.ui.contact_busy = true;
                if let Some(service) = &self.service {
                    service.respond_contact_request(&active_account_id, &request_id, true);
                }
            } else {
                let request = self
                    .state
                    .accounts
                    .iter()
                    .find(|account| account.id == active_account_id)
                    .and_then(|account| {
                        account
                            .incoming_contact_requests
                            .iter()
                            .find(|request| request.id == request_id)
                            .cloned()
                    });
                if let Some(request) = request {
                    if let Some(account) = self
                        .state
                        .accounts
                        .iter_mut()
                        .find(|account| account.id == active_account_id)
                    {
                        account.remove_contact_request(&request_id);
                        account.apply_contact(Contact {
                            user_id: request.from_user_id,
                            name: request.from_name,
                            avatar: request.from_avatar,
                            remark: String::new(),
                            is_contact: true,
                            is_star: false,
                            is_blocked: false,
                            source: "request".into(),
                            updated_at: request.updated_at,
                        });
                    }
                    self.toast_later(
                        t(lang, "contact_request_approved"),
                        IconName::Check,
                    );
                }
            }
        }
        if let Some(request_id) = reject_request {
            if is_real_account {
                self.ui.contact_busy = true;
                if let Some(service) = &self.service {
                    service.respond_contact_request(&active_account_id, &request_id, false);
                }
            } else if let Some(account) = self
                .state
                .accounts
                .iter_mut()
                .find(|account| account.id == active_account_id)
            {
                account.remove_contact_request(&request_id);
                self.toast_later(
                    t(lang, "contact_request_rejected"),
                    IconName::Check,
                );
            }
        }
        if let Some(request_id) = cancel_request {
            if is_real_account {
                if let Some(service) = &self.service {
                    service.cancel_contact_request(&active_account_id, &request_id);
                }
            } else if let Some(account) = self
                .state
                .accounts
                .iter_mut()
                .find(|account| account.id == active_account_id)
            {
                account.remove_contact_request(&request_id);
                self.toast_later(
                    t(lang, "contact_request_cancelled"),
                    IconName::Check,
                );
            }
        }
        if let Some(user_id) = start_chat {
            self.start_contact_chat(&active_account_id, &user_id);
        }
        if let Some((user_id, action)) = menu_action {
            match action {
                ContactMenuAction::Edit => {
                    if let Some(contact) = self
                        .state
                        .active_account()
                        .contact(&user_id)
                        .cloned()
                    {
                        let name = contact.display_name().to_string();
                        self.ui.contact_edit = Some(ContactEditState {
                            user_id: contact.user_id,
                            name,
                            remark: contact.remark,
                            source: contact.source,
                            is_star: contact.is_star,
                            is_blocked: contact.is_blocked,
                        });
                        self.ui.contact_edit_busy = false;
                        self.ui.contact_edit_error = None;
                    }
                }
                ContactMenuAction::ToggleStar => {
                    if let Some(contact) = self
                        .state
                        .active_account()
                        .contact(&user_id)
                        .cloned()
                    {
                        self.toggle_contact_star(
                            &active_account_id,
                            &user_id,
                            !contact.is_star,
                        );
                    }
                }
                ContactMenuAction::ToggleBlock => {
                    if let Some(contact) = self
                        .state
                        .active_account()
                        .contact(&user_id)
                        .cloned()
                    {
                        self.toggle_contact_block(
                            &active_account_id,
                            &user_id,
                            !contact.is_blocked,
                        );
                    }
                }
                ContactMenuAction::Remove => {
                    self.ui.confirm = Some(ConfirmAction::RemoveContact {
                        account_id: active_account_id.clone(),
                        user_id,
                    });
                }
            }
        }
        let _ = (is_real, compact);
        collapse_requested
    }

    pub(super) fn contact_edit_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let Some(mut edit) = self.ui.contact_edit.clone() else {
            return;
        };
        let busy = self.ui.contact_edit_busy;
        let error = self.ui.contact_edit_error.clone();
        let account_id = self.state.active_account().id.clone();
        let is_real = self.state.active_account().real.is_some();
        let mut close = false;
        let mut save = false;
        let mut remove = false;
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
                        .w(430.0)
                        .p(22.0)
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
                            ui.column().gap(1.0).children(|ui| {
                                ui.text(t(lang, "contact_edit"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                ui.text(format!("{} · {}", edit.name, edit.user_id))
                                    .text_size(10.5)
                                    .text_color(p.muted)
                                    .truncate();
                            });
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    form_field(
                        ui,
                        t(lang, "remark"),
                        &mut edit.remark,
                        false,
                        p,
                    );
                    ui.column().w_fill().gap(4.0).children(|ui| {
                        ui.text(t(lang, "contact_source"))
                            .text_size(11.0)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.ink2);
                        ui.text_input(&mut edit.source)
                            .w_fill()
                            .placeholder(t(lang, "contact_source_placeholder"))
                            .small();
                        ui.text(t(lang, "contact_source_placeholder"))
                            .text_size(9.5)
                            .text_color(p.faint);
                    });
                    if preference_toggle(
                        ui,
                        IconName::Star,
                        t(lang, "contact_starred"),
                        edit.is_star,
                        p,
                    ) {
                        edit.is_star = !edit.is_star;
                    }
                    if preference_toggle(
                        ui,
                        IconName::Shield,
                        t(lang, "contact_blocked"),
                        edit.is_blocked,
                        p,
                    ) {
                        edit.is_blocked = !edit.is_blocked;
                    }
                    if let Some(error) = &error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    ui.row()
                        .w_fill()
                        .items_center()
                        .justify_between()
                        .gap(8.0)
                        .pt(4.0)
                        .children(|ui| {
                            if ui
                                .button(t(lang, "remove_contact"))
                                .danger()
                                .ghost()
                                .small()
                                .disabled(busy)
                                .clicked()
                            {
                                remove = true;
                            }
                            ui.row().gap(8.0).children(|ui| {
                                if ui
                                    .button(t(lang, "cancel"))
                                    .ghost()
                                    .small()
                                    .disabled(busy)
                                    .clicked()
                                {
                                    close = true;
                                }
                                if ui
                                    .button(t(lang, "save_remark"))
                                    .primary()
                                    .small()
                                    .disabled(busy)
                                    .clicked()
                                {
                                    save = true;
                                }
                            });
                        });
                });
            });
        if close && !busy {
            self.ui.contact_edit = None;
            self.ui.contact_edit_error = None;
            return;
        }
        if remove && !busy {
            self.ui.contact_edit = None;
            self.ui.contact_edit_error = None;
            self.ui.confirm = Some(ConfirmAction::RemoveContact {
                account_id,
                user_id: edit.user_id,
            });
            return;
        }
        if save && !busy {
            if is_real {
                if let Some(service) = &self.service {
                    self.ui.contact_edit = Some(edit.clone());
                    self.ui.contact_edit_busy = true;
                    self.ui.contact_edit_error = None;
                    service.update_contact(
                        &account_id,
                        &edit.user_id,
                        None,
                        Some(edit.is_star),
                        Some(edit.is_blocked),
                        Some(edit.remark.trim().to_string()),
                        Some(edit.source.trim().to_string()),
                    );
                } else {
                    self.ui.contact_edit_error =
                        Some(t(lang, "contacts_load_failed").to_string());
                }
            } else {
                if let Some(account) = self
                    .state
                    .accounts
                    .iter_mut()
                    .find(|account| account.id == account_id)
                {
                    account.patch_contact(
                        &edit.user_id,
                        Some(edit.is_star),
                        Some(edit.is_blocked),
                        Some(edit.remark.clone()),
                        Some(edit.source.clone()),
                    );
                }
                self.ui.contact_edit = None;
                self.ui.contact_edit_error = None;
                self.toast_later(t(lang, "contact_edit_saved"), IconName::Check);
            }
            return;
        }
        if self.ui.contact_edit.is_some() {
            self.ui.contact_edit = Some(edit);
        }
    }

    pub(super) fn contact_privacy_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let mut allow = self.ui.contact_privacy_allow;
        let mut approval = self.ui.contact_privacy_approval;
        let busy = self.ui.contact_privacy_busy;
        let error = self.ui.contact_privacy_error.clone();
        let account_id = self.state.active_account().id.clone();
        let is_real = self.state.active_account().real.is_some();
        let mut close = false;
        let mut save = false;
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
                        .w(440.0)
                        .p(22.0)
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
                            ui.column().gap(1.0).children(|ui| {
                                ui.text(t(lang, "contact_privacy_title"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                ui.text(t(lang, "contact_privacy"))
                                    .text_size(10.5)
                                    .text_color(p.muted);
                            });
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                close = true;
                            }
                        });
                    if preference_toggle(
                        ui,
                        IconName::UserPlus,
                        t(lang, "contact_privacy_allow"),
                        allow,
                        p,
                    ) {
                        allow = !allow;
                    }
                    ui.text(t(lang, "contact_privacy_allow_hint"))
                        .text_size(10.5)
                        .text_color(p.muted);
                    if preference_toggle(
                        ui,
                        IconName::Shield,
                        t(lang, "contact_privacy_approval"),
                        approval,
                        p,
                    ) {
                        approval = !approval;
                    }
                    ui.text(t(lang, "contact_privacy_direct_hint"))
                        .text_size(10.5)
                        .text_color(p.muted);
                    if let Some(error) = &error {
                        ui.text(error).text_size(11.5).text_color(p.danger);
                    }
                    ui.row()
                        .w_fill()
                        .justify_end()
                        .gap(8.0)
                        .pt(4.0)
                        .children(|ui| {
                            if ui
                                .button(t(lang, "cancel"))
                                .ghost()
                                .small()
                                .disabled(busy)
                                .clicked()
                            {
                                close = true;
                            }
                            if ui
                                .button(t(lang, "contact_privacy_save"))
                                .primary()
                                .small()
                                .disabled(busy)
                                .clicked()
                            {
                                save = true;
                            }
                        });
                });
            });
        if close && !busy {
            self.ui.contact_privacy_open = false;
            self.ui.contact_privacy_error = None;
            return;
        }
        if save && !busy {
            self.ui.contact_privacy_allow = allow;
            self.ui.contact_privacy_approval = approval;
            if is_real {
                if let Some(service) = &self.service {
                    self.ui.contact_privacy_busy = true;
                    self.ui.contact_privacy_error = None;
                    service.update_contact_settings(&account_id, Some(allow), Some(approval));
                } else {
                    self.ui.contact_privacy_error =
                        Some(t(lang, "contacts_load_failed").to_string());
                }
            } else {
                if let Some(account) = self
                    .state
                    .accounts
                    .iter_mut()
                    .find(|account| account.id == account_id)
                {
                    account.contact_privacy = ContactPrivacy {
                        allow_add_contact: allow,
                        require_contact_approval: approval,
                    };
                    account.contact_privacy_loaded = true;
                }
                self.ui.contact_privacy_open = false;
                self.ui.contact_privacy_error = None;
                self.toast_later(t(lang, "contact_privacy_saved"), IconName::Check);
            }
            return;
        }
        self.ui.contact_privacy_allow = allow;
        self.ui.contact_privacy_approval = approval;
    }
}

fn contact_menu_items(
    ui: &mut Ui<'_>,
    lang: Lang,
    contact: &Contact,
    _p: &Palette,
) -> Option<ContactMenuAction> {
    let mut action = None;
    if ui
        .menu_item(t(lang, "contact_edit"))
        .icon(IconName::Edit)
        .clicked()
    {
        action = Some(ContactMenuAction::Edit);
    }
    if ui
        .menu_item(t(
            lang,
            if contact.is_star {
                "contact_unstar_action"
            } else {
                "contact_star_action"
            },
        ))
        .icon(IconName::Star)
        .clicked()
    {
        action = Some(ContactMenuAction::ToggleStar);
    }
    if ui
        .menu_item(t(
            lang,
            if contact.is_blocked {
                "contact_unblock_action"
            } else {
                "contact_block_action"
            },
        ))
        .icon(IconName::Shield)
        .clicked()
    {
        action = Some(ContactMenuAction::ToggleBlock);
    }
    ui.menu_separator();
    if ui
        .menu_item(t(lang, "remove_contact"))
        .icon(IconName::UserMinus)
        .danger()
        .clicked()
    {
        action = Some(ContactMenuAction::Remove);
    }
    action
}
