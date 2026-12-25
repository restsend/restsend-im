use super::*;

impl DesktopApp {
    pub(super) fn login_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let mut form = LoginForm {
                endpoint: self.ui.login_form.endpoint.clone(),
                email: self.ui.login_form.email.clone(),
                password: self.ui.login_form.password.clone(),
                token: self.ui.login_form.token.clone(),
            };
            let busy = self.ui.login_busy;
            let sso_waiting = self.ui.sso_waiting;
            let boot = bootstrap::load();
            let mut sso_clicked = false;
            let mut close = false;
            let mut submit = false;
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
                                ui.text(t(lang, "add_account_title"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                    close = true;
                                }
                            });
                        ui.text(t(lang, "add_account_subtitle"))
                            .text_size(11.5)
                            .text_color(p.muted);
                        form_field(ui, t(lang, "server_url"), &mut form.endpoint, false, p);
                        form_field(ui, t(lang, "email"), &mut form.email, false, p);
                        form_field(ui, t(lang, "password"), &mut form.password, true, p);
                        form_field(ui, t(lang, "token_optional"), &mut form.token, true, p);
                        if boot.oauth_config().is_some() {
                            ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                ui.text(t(lang, "sso_or"))
                                    .text_size(10.0)
                                    .text_color(p.faint);
                                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                            });
                            ui.row().w_fill().justify_center().children(|ui| {
                                if ui
                                    .button(if sso_waiting {
                                        t(lang, "sso_reopen")
                                    } else {
                                        t(lang, "sso_sign_in")
                                    })
                                    .outline()
                                    .small()
                                    .icon(IconName::Shield)
                                    .disabled(busy || form.endpoint.trim().is_empty())
                                    .clicked()
                                {
                                    sso_clicked = true;
                                }
                            });
                            if sso_waiting {
                                ui.text(t(lang, "sso_waiting_hint"))
                                    .text_size(10.0)
                                    .text_color(p.muted);
                            }
                        }
                        if let Some(error) = &self.ui.login_error {
                            ui.text(error).text_size(11.5).text_color(p.danger);
                        }
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_end()
                            .gap(8.0)
                            .pt(6.0)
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
                                let can_submit = !form.endpoint.trim().is_empty()
                                    && !form.email.trim().is_empty()
                                    && (!form.password.is_empty() || !form.token.trim().is_empty());
                                if ui
                                    .button(if busy {
                                        t(lang, "signing_in")
                                    } else {
                                        t(lang, "sign_in")
                                    })
                                    .primary()
                                    .small()
                                    .loading(busy)
                                    .disabled(busy || !can_submit)
                                    .clicked()
                                {
                                    submit = true;
                                }
                            });
                    });
                });

            self.ui.login_form = form;
            if close && !busy {
                self.ui.login_open = false;
                self.ui.login_error = None;
            }
            if sso_clicked && !busy {
                let endpoint = self.ui.login_form.endpoint.trim().to_string();
                self.start_sso_login(ui, &endpoint);
            }
            if submit && !busy {
                self.ui.login_busy = true;
                self.ui.login_error = None;
                self.begin_login(ui);
            }
        }

    pub(super) fn begin_login(&mut self, _ui: &mut Ui<'_>) {
            let form = &self.ui.login_form;
            if form.endpoint.trim().is_empty() || form.email.trim().is_empty() {
                self.ui.login_busy = false;
                self.ui.login_error = Some(t(self.state.lang, "login_required").to_string());
                return;
            }
            if let Some(service) = &self.service {
                service.login(
                    form.endpoint.trim().to_string(),
                    form.email.trim().to_string(),
                    form.password.clone(),
                    form.token.clone(),
                );
            } else {
                self.ui.login_busy = false;
                self.ui.login_error = Some(format!(
                    "{}: {}",
                    t(self.state.lang, "login_failed"),
                    t(self.state.lang, "backend_not_ready")
                ));
            }
        }
}
