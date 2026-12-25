use super::*;

impl DesktopApp {
    pub(super) fn contact_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let mut query = self.ui.contact_query.clone();
            let busy = self.ui.contact_busy;
            let result = self.ui.contact_result.clone();
            let error = self.ui.contact_error.clone();
            let mut lookup = false;
            let mut set_contact: Option<bool> = None;
            let mut remove_contact_request = false;
            let mut start_chat = false;
            let profile_mode = self.ui.profile_mode;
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
                                ui.text(if profile_mode {
                                    t(lang, "user_profile")
                                } else {
                                    t(lang, "add_contact")
                                })
                                .text_size(18.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink);
                                if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                    close = true;
                                }
                            });
                        ui.text(t(lang, "contacts_hint"))
                            .text_size(11.5)
                            .text_color(p.muted);
                        form_field(ui, t(lang, "contact_id"), &mut query, false, p);
                        if let Some(user) = &result {
                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .gap(8.0)
                                    .p(11.0)
                                    .bg(p.surface2)
                                    .border(1.0, p.line)
                                    .rounded(11.0),
                            )
                            .children(|ui| {
                                ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                                    let initials = L::same(first_letter(&user.name));
                                    let avatar = Avatar::Initials {
                                        initials,
                                        hue: Hue::from_seed(&user.user_id),
                                    };
                                    draw_avatar(ui, &avatar, 38.0, p.surface2, p);
                                    ui.column().w_fill().gap(1.0).children(|ui| {
                                        if user.name != user.user_id {
                                            ui.text(&user.name)
                                                .text_size(13.0)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.ink)
                                                .truncate();
                                            ui.text(&user.user_id)
                                                .text_size(10.5)
                                                .text_color(p.muted)
                                                .truncate();
                                        } else {
                                            ui.text(&user.user_id)
                                                .text_size(13.0)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.ink)
                                                .truncate();
                                        }
                                    });
                                    ui.container(
                                        Style::row()
                                            .h(22.0)
                                            .px(8.0)
                                            .items_center()
                                            .bg(if user.is_contact {
                                                p.accent_soft
                                            } else {
                                                p.surface3
                                            })
                                            .rounded(99.0),
                                    )
                                    .children(|ui| {
                                        ui.text(if user.is_contact {
                                            t(lang, "contact_present")
                                        } else {
                                            t(lang, "contact_absent")
                                        })
                                        .text_size(9.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(
                                            if user.is_contact {
                                                p.accent_strong
                                            } else {
                                                p.muted
                                            },
                                        );
                                    });
                                });
                                if !user.remark.trim().is_empty() {
                                    ui.text(format!("{}: {}", t(lang, "remark"), user.remark))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                }
                            });
                        }
                        if let Some(error) = &error {
                            ui.text(error).text_size(11.5).text_color(p.danger);
                        }
                        let can_lookup = !query.trim().is_empty() && !busy;
                        ui.row()
                            .w_fill()
                            .items_center()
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
                                if let Some(user) = &result {
                                    if self.state.active_account().real.is_some()
                                        && ui
                                            .button(t(lang, "start_chat"))
                                            .outline()
                                            .small()
                                            .disabled(busy)
                                            .clicked()
                                    {
                                        start_chat = true;
                                    }
                                    let _ = user;
                                    if user.is_contact {
                                        if ui
                                            .button(t(lang, "remove_contact"))
                                            .outline()
                                            .small()
                                            .disabled(busy)
                                            .clicked()
                                        {
                                            remove_contact_request = true;
                                        }
                                    } else if ui
                                        .button(t(lang, "add_contact"))
                                        .primary()
                                        .small()
                                        .disabled(busy)
                                        .clicked()
                                    {
                                        set_contact = Some(true);
                                    }
                                }
                                if ui
                                    .button(t(lang, "group_lookup"))
                                    .outline()
                                    .small()
                                    .disabled(!can_lookup)
                                    .loading(busy)
                                    .clicked()
                                {
                                    lookup = true;
                                }
                            });
                    });
                });
            self.ui.contact_query = query;
            if close && !busy {
                self.ui.contacts_open = false;
                self.ui.contact_error = None;
            }
            let account_id = self.state.active_account().id.clone();
            if remove_contact_request && !busy {
                if let Some(user) = &self.ui.contact_result {
                    self.ui.confirm = Some(ConfirmAction::RemoveContact {
                        account_id: account_id.clone(),
                        user_id: user.user_id.clone(),
                    });
                }
            }
            if lookup && !busy && !self.ui.contact_query.trim().is_empty() {
                self.ui.contact_busy = true;
                self.ui.contact_error = None;
                if let Some(service) = &self.service {
                    service.lookup_user(&account_id, self.ui.contact_query.trim());
                }
            } else if let Some(contact) = set_contact {
                if let Some(user) = &self.ui.contact_result {
                    let user_id = user.user_id.clone();
                    self.ui.contact_busy = true;
                    self.ui.contact_error = None;
                    if let Some(service) = &self.service {
                        service.set_contact(&account_id, &user_id, contact);
                    }
                }
            } else if start_chat {
                if let Some(user) = &self.ui.contact_result {
                    let user_id = user.user_id.clone();
                    if let Some(service) = &self.service {
                        service.open_direct_chat(&account_id, &user_id);
                        self.ui.contacts_open = false;
                        self.ui.profile_mode = false;
                    }
                }
            }
            if close && !busy {
                self.ui.profile_mode = false;
            }
        }
}
