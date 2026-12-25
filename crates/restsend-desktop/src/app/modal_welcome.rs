use super::*;

impl DesktopApp {
    pub(super) fn welcome_screen(&mut self, ui: &mut Ui<'_>, p: &Palette, w: f32, h: f32) {
            let lang = self.state.lang;
            let theme = self.state.theme;
            let mut form = LoginForm {
                endpoint: self.ui.login_form.endpoint.clone(),
                email: self.ui.login_form.email.clone(),
                password: self.ui.login_form.password.clone(),
                token: self.ui.login_form.token.clone(),
            };
            let busy = self.ui.login_busy;
            let error = self.ui.login_error.clone();
            let sso_waiting = self.ui.sso_waiting;
            let mut sso_clicked = false;
            let mut submit = false;
            let mut set_theme: Option<ThemeMode> = None;
            let mut set_lang: Option<Lang> = None;
            let left_w = (w * 0.42).clamp(360.0, 560.0);
            let boot = bootstrap::load();
            let brand = boot.brand_title();
            let oem_custom = !boot
                .oem_name()
                .eq_ignore_ascii_case(bootstrap::DEFAULT_OEM_NAME);
            let tagline = boot
                .welcome_tagline
                .clone()
                .unwrap_or_else(|| t(lang, "welcome_tagline").to_string());
            let custom_icon = boot
                .oem_icon_bytes()
                .and_then(|bytes| Bitmap::from_png(&bytes).ok());
            let welcome_title = if oem_custom {
                match lang {
                    Lang::Zh => format!("登录到 {}", boot.oem_name()),
                    Lang::En => format!("Sign in to {}", boot.oem_name()),
                }
            } else {
                t(lang, "welcome_title").to_string()
            };
            let welcome_note = if oem_custom {
                match lang {
                    Lang::Zh => format!(
                        "使用任意 {} 服务，登录后会话会同步到本机。",
                        boot.oem_name()
                    ),
                    Lang::En => format!(
                        "Use any {} server. Chats sync locally after sign-in.",
                        boot.oem_name()
                    ),
                }
            } else {
                t(lang, "welcome_note").to_string()
            };
            let welcome_point_real = if oem_custom {
                match lang {
                    Lang::Zh => format!("直接连接真实 {} 服务", boot.oem_name()),
                    Lang::En => format!("Connects straight to a real {} server", boot.oem_name()),
                }
            } else {
                t(lang, "welcome_point_real").to_string()
            };
            let about_line = boot
                .product_note
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if oem_custom {
                        match lang {
                            Lang::Zh => format!("{} · 原生客户端", boot.oem_name()),
                            Lang::En => format!("{} · native client", boot.oem_name()),
                        }
                    } else {
                        t(lang, "about").to_string()
                    }
                });

            ui.row().w(w).h(h).gap(0.0).children(|ui| {
                // Brand side
                ui.column()
                    .w(left_w)
                    .h_fill()
                    .bg_gradient(p.rail_gradient())
                    .p(40.0)
                    .justify_between()
                    .children(|ui| {
                        ui.column().gap(18.0).children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(48.0, 48.0)
                                    .items_center()
                                    .justify_center()
                                    .rounded(15.0)
                                    .bg(p.rail_ink.alpha(0.10))
                                    .border(1.0, p.rail_ink.alpha(0.14)),
                            )
                            .children(|ui| {
                                if let Some(bitmap) = &custom_icon {
                                    ui.image(bitmap).size(28.0, 28.0);
                                } else {
                                    ui.icon(IconName::Sparkle).size(24.0).text_color(p.rail_ink);
                                }
                            });
                            ui.text(&brand)
                                .text_size(30.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.rail_ink);
                            ui.text(&tagline)
                                .text_size(14.0)
                                .text_color(p.rail_ink.alpha(0.80));
                            ui.container(
                                Style::row()
                                    .w(36.0)
                                    .h(2.0)
                                    .rounded(1.0)
                                    .bg(p.rail_ink.alpha(0.22))
                                    .my(8.0),
                            );
                            for key in [
                                "welcome_point_accounts",
                                "welcome_point_work",
                                "welcome_point_real",
                            ] {
                                let label = if key == "welcome_point_real" {
                                    welcome_point_real.as_str()
                                } else {
                                    t(lang, key)
                                };
                                ui.row().gap(9.0).items_center().children(|ui| {
                                    ui.icon(IconName::Check)
                                        .size(15.0)
                                        .text_color(p.rail_ink.alpha(0.85));
                                    ui.text(label)
                                        .text_size(12.5)
                                        .text_color(p.rail_ink.alpha(0.76));
                                });
                            }
                        });
                        ui.text(&about_line)
                            .text_size(10.5)
                            .text_color(p.rail_ink.alpha(0.52));
                    });

                // Sign-in side
                ui.column()
                    .w(Sizing::FILL)
                    .h_fill()
                    .bg(p.chat_bg)
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .justify_end()
                            .px(26.0)
                            .pt(20.0)
                            .gap(8.0)
                            .children(|ui| {
                                let lang_label = if lang == Lang::Zh {
                                    "English"
                                } else {
                                    "简体中文"
                                };
                                if choice_chip(ui, lang_label, false, p) {
                                    set_lang = Some(lang.toggle());
                                }
                                let theme_label = match theme {
                                    ThemeMode::Light => t(lang, "dark"),
                                    ThemeMode::Dark => t(lang, "light"),
                                };
                                if choice_chip(ui, theme_label, false, p) {
                                    set_theme = Some(theme.toggled());
                                }
                            });
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h_fill()
                                .items_center()
                                .justify_center()
                                .px(30.0)
                                .pb(36.0),
                        )
                        .children(|ui| {
                            ui.container(
                                Style::column()
                                    .w(430.0)
                                    .max_w(480.0)
                                    .p(26.0)
                                    .gap(11.0)
                                    .bg(p.surface)
                                    .border(1.0, p.line)
                                    .rounded(20.0),
                            )
                            .children(|ui| {
                                ui.row().w_fill().items_center().gap(9.0).children(|ui| {
                                    ui.icon(IconName::Shield)
                                        .size(19.0)
                                        .text_color(p.accent_strong);
                                    ui.text(&welcome_title)
                                        .text_size(19.0)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.ink);
                                });
                                ui.text(&welcome_note).text_size(11.5).text_color(p.muted);
                                form_field(ui, t(lang, "server_url"), &mut form.endpoint, false, p);
                                form_field(ui, t(lang, "email"), &mut form.email, false, p);
                                form_field(ui, t(lang, "password"), &mut form.password, true, p);
                                form_field(ui, t(lang, "token_optional"), &mut form.token, true, p);
                                if boot.oauth_config().is_some() {
                                    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                        ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                        ui.text(t(lang, "sso_or"))
                                            .text_size(10.5)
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
                                            .icon(IconName::Shield)
                                            .disabled(busy || form.endpoint.trim().is_empty())
                                            .clicked()
                                        {
                                            sso_clicked = true;
                                        }
                                    });
                                    if sso_waiting {
                                        ui.text(t(lang, "sso_waiting_hint"))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                    }
                                }
                                if let Some(error) = &error {
                                    ui.text(error).text_size(11.5).text_color(p.danger);
                                }
                                ui.row()
                                    .w_fill()
                                    .items_center()
                                    .justify_end()
                                    .pt(8.0)
                                    .children(|ui| {
                                        let can_submit = !form.endpoint.trim().is_empty()
                                            && !form.email.trim().is_empty()
                                            && (!form.password.is_empty()
                                                || !form.token.trim().is_empty());
                                        if ui
                                            .button(if busy {
                                                t(lang, "signing_in")
                                            } else {
                                                t(lang, "welcome_sign_in")
                                            })
                                            .primary()
                                            .loading(busy)
                                            .disabled(busy || !can_submit)
                                            .clicked()
                                        {
                                            submit = true;
                                        }
                                    });
                            });
                        });
                    });
            });

            self.ui.login_form = form;
            if let Some(theme) = set_theme {
                self.state.theme = theme;
                self.persist();
            }
            if let Some(lang) = set_lang {
                self.state.lang = lang;
                self.persist();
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
}
