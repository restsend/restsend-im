use super::*;

impl DesktopApp {
    pub(super) fn settings_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let theme = self.state.theme;
            let settings_boot = bootstrap::load();
            let settings_oem_custom = !settings_boot
                .oem_name()
                .eq_ignore_ascii_case(bootstrap::DEFAULT_OEM_NAME);
            let settings_about_line = settings_boot
                .product_note
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if settings_oem_custom {
                        match lang {
                            Lang::Zh => format!("{} · 原生客户端", settings_boot.oem_name()),
                            Lang::En => format!("{} · native client", settings_boot.oem_name()),
                        }
                    } else {
                        t(lang, "about").to_string()
                    }
                });
            let accounts = self.state.accounts.clone();
            let active_account_index = self.state.active_account;
            let active_account = self.state.active_account().clone();
            if active_account.real.is_some()
                && self.ui.profile_name_for.as_deref() != Some(active_account.id.as_str())
            {
                self.ui.profile_name_for = Some(active_account.id.clone());
                self.ui.profile_name_input = active_account.name.get(lang).to_string();
            }
            let mut profile_name_input = self.ui.profile_name_input.clone();
            let mut save_profile_name = false;
            let mut choose_avatar = false;
            let avatar_to_load: Option<PathBuf> = ui
                .file_dialog_result("avatar-file")
                .and_then(|paths| paths.first().cloned());
            let mut ask_confirm: Option<ConfirmAction> = None;
            let mut set_theme: Option<ThemeMode> = None;
            let mut set_lang: Option<Lang> = None;
            let mut search_shortcut = self.search_shortcut.clone();
            let mut select_shortcut = self.select_shortcut.clone();
            let orig_search_shortcut = search_shortcut.clone();
            let orig_select_shortcut = select_shortcut.clone();
            let mut switch_to: Option<usize> = None;
            let mut sync_account: Option<String> = None;
            let mut close = false;
            let mut choose_background = false;
            let mut rename_clicked: Option<String> = None;
            let mut open_contacts = false;
            let mut tag_edit_finished: Option<(String, String)> = None;
            let mut settings_tab = self.ui.settings_tab;
            let editing_tag = self.ui.settings_tag_edit.clone();
            let mut tag_edit_input = self.ui.settings_tag_input.clone();
            let bg_to_load: Option<PathBuf> = ui
                .file_dialog_result("chat-bg")
                .and_then(|paths| paths.first().cloned());
            let download_dir_to_load: Option<PathBuf> = ui
                .file_dialog_result("download-folder")
                .and_then(|paths| paths.first().cloned());
            let sound_to_load: Option<PathBuf> = ui
                .file_dialog_result("sound-file")
                .and_then(|paths| paths.first().cloned());
            let mut download_dir = self.download_dir.clone();
            let mut notify_sound = self.notify_sound;
            let mut notify_sound_kind = self.notify_sound_kind.clone();
            let mut notify_sound_path = self.notify_sound_path.clone();
            let mut telemetry_enabled = self.telemetry_enabled;
            let mut update_auto_check = self.update_auto_check;
            let mut choose_download_folder = false;
            let mut open_download_folder = false;
            let mut reset_download_folder = false;
            let mut choose_sound = false;
            let mut preview_sound = false;
            let mut reset_sound = false;
            let mut check_update_clicked = false;
            let mut download_update_clicked = false;
            let mut open_update_file = false;
            let mut open_update_folder = false;
            let mut telemetry_test_clicked = false;
            let mut open_help_requested = false;
            let update_checking = self.ui.update_checking;
            let update_downloading = self.ui.update_downloading;
            let update_available = self.ui.update_available.clone();
            let update_downloaded = self.ui.update_downloaded.clone();
            let update_error = self.ui.update_error.clone();
            let update_uptodate = self.ui.update_uptodate;
            let mut tag_map: std::collections::BTreeMap<String, (L, usize, u32)> =
                std::collections::BTreeMap::new();
            for chat in &self.state.active_account().chats {
                if let Some(tag) = &chat.tag {
                    let entry = tag_map
                        .entry(tag.zh.clone())
                        .or_insert_with(|| (tag.clone(), 0, 0));
                    entry.1 += 1;
                    entry.2 = entry.2.saturating_add(chat.unread);
                }
            }
            let tag_rows: Vec<(String, L, usize, u32)> = tag_map
                .into_iter()
                .map(|(key, (tag, chats, unread))| (key, tag, chats, unread))
                .collect();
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
                            .w(600.0)
                            .max_w(680.0)
                            .max_h(860.0)
                            .p(22.0)
                            .gap(12.0)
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
                                ui.text(t(lang, "settings"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                    close = true;
                                }
                            });
                        ui.row().w_fill().gap(2.0).items_center().children(|ui| {
                            for (value, key) in [
                                (SettingsTab::General, "settings_tab_general"),
                                (SettingsTab::Chat, "settings_tab_chat"),
                                (SettingsTab::Files, "settings_tab_files"),
                                (SettingsTab::Accounts, "settings_tab_accounts"),
                                (SettingsTab::Contacts, "settings_tab_contacts"),
                                (SettingsTab::Tags, "settings_tab_tags"),
                                (SettingsTab::About, "settings_tab_about"),
                            ] {
                                let active = settings_tab == value;
                                let (_, resp) = ui
                                    .container(
                                        Style::column()
                                            .gap(4.0)
                                            .px(10.0)
                                            .pt(5.0)
                                            .pb(2.0)
                                            .items_center(),
                                    )
                                    .children_with_response(|ui| {
                                        ui.text(t(lang, key))
                                            .text_size(12.5)
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(if active { p.ink } else { p.muted });
                                        ui.container(Style::row().w(18.0).h(2.0).rounded(1.0).bg(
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
                                    settings_tab = value;
                                }
                            }
                        });
                        ui.container(Style::row().w_fill().h(1.0).bg(p.line));

                        ui.scroll().w_fill().max_h(620.0).children(|ui| {
                            ui.column().w_fill().gap(14.0).children(|ui| {
                                if settings_tab == SettingsTab::General {
                                    section_heading(ui, t(lang, "appearance"), p);
                                    ui.row().gap(8.0).children(|ui| {
                                        if choice_chip(
                                            ui,
                                            t(lang, "light"),
                                            theme == ThemeMode::Light,
                                            p,
                                        ) {
                                            set_theme = Some(ThemeMode::Light);
                                        }
                                        if choice_chip(ui, t(lang, "dark"), theme == ThemeMode::Dark, p)
                                        {
                                            set_theme = Some(ThemeMode::Dark);
                                        }
                                    });

                                    section_heading(ui, t(lang, "language"), p);
                                    ui.row().gap(8.0).children(|ui| {
                                        if choice_chip(ui, t(lang, "chinese"), lang == Lang::Zh, p) {
                                            set_lang = Some(Lang::Zh);
                                        }
                                        if choice_chip(ui, t(lang, "english"), lang == Lang::En, p) {
                                            set_lang = Some(Lang::En);
                                        }
                                    });
                                }
                                if settings_tab == SettingsTab::Chat {
                                    section_heading(ui, t(lang, "chat_background"), p);
                                    ui.row().w_fill().gap(10.0).items_center().children(|ui| {
                                        ui.container(
                                            Style::row()
                                                .w(96.0)
                                                .h(54.0)
                                                .items_center()
                                                .justify_center()
                                                .bg(p.surface2)
                                                .border(1.0, p.line)
                                                .rounded(9.0)
                                                .overflow_hidden(),
                                        )
                                        .children(|ui| {
                                            if let Some(bg) = self.chat_bg_source.as_ref() {
                                                ui.image(bg).w(Sizing::FILL).h(Sizing::FILL);
                                            } else {
                                                ui.icon(IconName::Image).size(20.0).text_color(p.faint);
                                            }
                                        });
                                        ui.column().w_fill().gap(2.0).children(|ui| {
                                            let sub = if self.chat_background_path.trim().is_empty() {
                                                t(lang, "no_background").to_string()
                                            } else {
                                                std::path::Path::new(&self.chat_background_path)
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().to_string())
                                                    .unwrap_or_else(|| {
                                                        self.chat_background_path.clone()
                                                    })
                                            };
                                            ui.text(sub).text_size(11.5).text_color(p.ink).truncate();
                                            ui.row().gap(6.0).children(|ui| {
                                                if ui
                                                    .button(t(lang, "choose_image"))
                                                    .outline()
                                                    .small()
                                                    .clicked()
                                                {
                                                    choose_background = true;
                                                }
                                                if !self.chat_background_path.trim().is_empty()
                                                    && ui
                                                        .button(t(lang, "remove_image"))
                                                        .ghost()
                                                        .small()
                                                        .clicked()
                                                {
                                                    ask_confirm = Some(ConfirmAction::RemoveBackground);
                                                }
                                            });
                                        });
                                    });

                                    section_heading(ui, t(lang, "shortcuts"), p);
                                    ui.column().w_fill().gap(6.0).children(|ui| {
                                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                            ui.text(t(lang, "shortcut_search"))
                                                .text_size(11.5)
                                                .text_color(p.ink2)
                                                .w(120.0);
                                            if choice_chip(
                                                ui,
                                                "Ctrl/⌘ K",
                                                search_shortcut == "mod+k",
                                                p,
                                            ) {
                                                search_shortcut = "mod+k".into();
                                            }
                                            if choice_chip(
                                                ui,
                                                "Ctrl/⌘ F",
                                                search_shortcut == "mod+f",
                                                p,
                                            ) {
                                                search_shortcut = "mod+f".into();
                                            }
                                        });
                                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                            ui.text(t(lang, "shortcut_select"))
                                                .text_size(11.5)
                                                .text_color(p.ink2)
                                                .w(120.0);
                                            if choice_chip(
                                                ui,
                                                "Ctrl/⌘ ⇧ M",
                                                select_shortcut == "mod-shift-m",
                                                p,
                                            ) {
                                                select_shortcut = "mod-shift-m".into();
                                            }
                                            if choice_chip(
                                                ui,
                                                "Ctrl/⌘ ⇧ S",
                                                select_shortcut == "mod-shift-s",
                                                p,
                                            ) {
                                                select_shortcut = "mod-shift-s".into();
                                            }
                                        });
                                        ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                            ui.text(t(lang, "shortcut_paste"))
                                                .text_size(11.5)
                                                .text_color(p.ink2)
                                                .w(180.0);
                                            ui.text("Ctrl/⌘ ⇧ V").text_size(11.0).text_color(p.muted);
                                        });
                                    });
                                }
                                if settings_tab == SettingsTab::Files {
                                    section_heading(ui, t(lang, "save_directory"), p);
                                    let save_dir = platform::resolve_download_dir(&download_dir);
                                    ui.container(
                                        Style::column()
                                            .w_fill()
                                            .p(10.0)
                                            .gap(6.0)
                                            .bg(p.paper)
                                            .border(1.0, p.line)
                                            .rounded(11.0),
                                    )
                                    .children(|ui| {
                                        ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                            ui.icon(IconName::FolderOpen)
                                                .size(17.0)
                                                .text_color(p.accent_strong);
                                            ui.column().w_fill().gap(2.0).children(|ui| {
                                                ui.text(save_dir.to_string_lossy())
                                                    .text_size(11.5)
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.ink)
                                                    .truncate();
                                                if download_dir.trim().is_empty() {
                                                    ui.text(t(lang, "default_directory"))
                                                        .text_size(10.0)
                                                        .text_color(p.muted);
                                                }
                                                ui.text(t(lang, "save_directory_hint"))
                                                    .text_size(10.0)
                                                    .text_color(p.muted);
                                            });
                                        });
                                        ui.row().w_fill().gap(6.0).children(|ui| {
                                            if ui
                                                .button(t(lang, "choose_folder"))
                                                .outline()
                                                .small()
                                                .icon(IconName::FolderOpen)
                                                .clicked()
                                            {
                                                choose_download_folder = true;
                                            }
                                            if ui
                                                .button(t(lang, "open_folder"))
                                                .outline()
                                                .small()
                                                .icon(IconName::Folder)
                                                .clicked()
                                            {
                                                open_download_folder = true;
                                            }
                                            if !download_dir.trim().is_empty()
                                                && ui
                                                    .button(t(lang, "reset_default"))
                                                    .ghost()
                                                    .small()
                                                    .clicked()
                                            {
                                                reset_download_folder = true;
                                            }
                                        });
                                    });

                                    section_heading(ui, t(lang, "notification_sound"), p);
                                    if preference_toggle(
                                        ui,
                                        IconName::Bell,
                                        t(lang, "notification_sound"),
                                        notify_sound,
                                        p,
                                    ) {
                                        notify_sound = !notify_sound;
                                    }
                                    ui.text(t(lang, "notification_sound_hint"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                    if notify_sound {
                                        ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                            for (value, key) in [
                                                ("chime", "sound_chime"),
                                                ("soft", "sound_soft"),
                                                ("alert", "sound_alert"),
                                            ] {
                                                if choice_chip(
                                                    ui,
                                                    t(lang, key),
                                                    notify_sound_kind == value,
                                                    p,
                                                ) {
                                                    notify_sound_kind = value.into();
                                                }
                                            }
                                        });
                                        let custom_active = !notify_sound_path.trim().is_empty();
                                        ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                            ui.icon(if custom_active {
                                                IconName::Bell
                                            } else {
                                                IconName::Play
                                            })
                                            .size(13.0)
                                            .text_color(p.accent_strong);
                                            ui.text(if custom_active {
                                                t(lang, "sound_custom_active")
                                            } else {
                                                t(lang, "sound_builtin")
                                            })
                                            .text_size(11.0)
                                            .text_color(p.ink2)
                                            .w_fill()
                                            .truncate();
                                            if custom_active {
                                                ui.text(
                                                    std::path::Path::new(&notify_sound_path)
                                                        .file_name()
                                                        .map(|n| n.to_string_lossy().to_string())
                                                        .unwrap_or_else(|| notify_sound_path.clone()),
                                                )
                                                .text_size(10.5)
                                                .text_color(p.muted)
                                                .truncate();
                                            }
                                        });
                                        ui.row().w_fill().gap(6.0).children(|ui| {
                                            if ui
                                                .button(t(lang, "sound_preview"))
                                                .outline()
                                                .small()
                                                .icon(IconName::Play)
                                                .clicked()
                                            {
                                                preview_sound = true;
                                            }
                                            if ui
                                                .button(t(lang, "sound_choose"))
                                                .outline()
                                                .small()
                                                .clicked()
                                            {
                                                choose_sound = true;
                                            }
                                            if custom_active
                                                && ui
                                                    .button(t(lang, "sound_reset"))
                                                    .ghost()
                                                    .small()
                                                    .clicked()
                                            {
                                                reset_sound = true;
                                            }
                                        });
                                    }
                                }
                                if settings_tab == SettingsTab::About {
                                    let boot = bootstrap::load();
                                    section_heading(ui, t(lang, "current_version"), p);
                                    ui.container(
                                        Style::column()
                                            .w_fill()
                                            .p(11.0)
                                            .gap(3.0)
                                            .bg(p.paper)
                                            .border(1.0, p.line)
                                            .rounded(11.0),
                                    )
                                    .children(|ui| {
                                        ui.text(boot.brand_title())
                                            .text_size(15.0)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.ink);
                                        ui.text(build_info::short_version(lang))
                                            .text_size(11.0)
                                            .text_color(p.ink2);
                                        ui.text(format!(
                                            "{}: {}",
                                            t(lang, "oem_bootstrap"),
                                            boot.source
                                        ))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                    });

                                    section_heading(ui, t(lang, "update_section"), p);
                                    if preference_toggle(
                                        ui,
                                        IconName::Download,
                                        t(lang, "update_auto_check"),
                                        update_auto_check,
                                        p,
                                    ) {
                                        update_auto_check = !update_auto_check;
                                    }
                                    let update_url = boot.update_url();
                                    if update_url.is_empty() {
                                        ui.text(t(lang, "update_not_configured"))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                    } else {
                                        ui.text(format!(
                                            "{}: {} · {}: {}",
                                            t(lang, "update_source"),
                                            update_url,
                                            t(lang, "update_channel"),
                                            boot.environment()
                                        ))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                        if update_checking {
                                            ui.row().gap(7.0).items_center().children(|ui| {
                                                ui.spinner().size(12.0);
                                                ui.text(t(lang, "checking_update"))
                                                    .text_size(11.0)
                                                    .text_color(p.ink2);
                                            });
                                        } else if update_downloading {
                                            ui.row().gap(7.0).items_center().children(|ui| {
                                                ui.spinner().size(12.0);
                                                ui.text(t(lang, "downloading_update"))
                                                    .text_size(11.0)
                                                    .text_color(p.ink2);
                                            });
                                        } else if let Some(error) = &update_error {
                                            ui.text(format!("{}: {error}", t(lang, "update_failed")))
                                                .text_size(11.0)
                                                .text_color(p.danger);
                                        } else if let Some(pending) = &update_downloaded {
                                            ui.text(format!(
                                                "{} · v{}",
                                                t(lang, "update_downloaded"),
                                                pending.version
                                            ))
                                            .text_size(12.0)
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.accent_strong);
                                            if !pending.notes.trim().is_empty() {
                                                ui.text(format!(
                                                    "{}: {}",
                                                    t(lang, "update_notes"),
                                                    pending.notes
                                                ))
                                                .text_size(10.5)
                                                .text_color(p.muted);
                                            }
                                        } else if let Some((info, forced)) = &update_available {
                                            ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                                ui.text(format!(
                                                    "{} v{}",
                                                    t(lang, "update_available"),
                                                    info.version
                                                ))
                                                .text_size(12.0)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.accent_strong);
                                                if *forced {
                                                    ui.container(
                                                        Style::row()
                                                            .h(18.0)
                                                            .px(6.0)
                                                            .items_center()
                                                            .bg(p.amber_soft)
                                                            .rounded(99.0),
                                                    )
                                                    .children(|ui| {
                                                        ui.text(t(lang, "update_forced"))
                                                            .text_size(9.0)
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.amber_ink);
                                                    });
                                                }
                                            });
                                            if let Some(notes) = &info.notes {
                                                if !notes.trim().is_empty() {
                                                    ui.text(format!(
                                                        "{}: {}",
                                                        t(lang, "update_notes"),
                                                        notes
                                                    ))
                                                    .text_size(10.5)
                                                    .text_color(p.muted);
                                                }
                                            }
                                        } else if update_uptodate {
                                            ui.row().gap(6.0).items_center().children(|ui| {
                                                ui.icon(IconName::Check)
                                                    .size(13.0)
                                                    .text_color(p.accent_strong);
                                                ui.text(t(lang, "update_uptodate"))
                                                    .text_size(11.0)
                                                    .text_color(p.ink2);
                                            });
                                        }
                                        ui.row().w_fill().gap(6.0).pt(2.0).children(|ui| {
                                            if ui
                                                .button(t(lang, "check_update"))
                                                .outline()
                                                .small()
                                                .icon(IconName::Cloud)
                                                .loading(update_checking)
                                                .disabled(update_checking || update_downloading)
                                                .clicked()
                                            {
                                                check_update_clicked = true;
                                            }
                                            if let Some((info, _)) = &update_available {
                                                if !info.url.trim().is_empty()
                                                    && info
                                                        .sha256
                                                        .as_deref()
                                                        .is_some_and(|v| !v.trim().is_empty())
                                                    && ui
                                                        .button(t(lang, "download_update"))
                                                        .primary()
                                                        .small()
                                                        .icon(IconName::Download)
                                                        .loading(update_downloading)
                                                        .disabled(update_downloading || update_checking)
                                                        .clicked()
                                                {
                                                    download_update_clicked = true;
                                                }
                                            }
                                            if let Some(pending) = &update_downloaded {
                                                if std::path::Path::new(&pending.path).is_file()
                                                    && ui
                                                        .button(t(lang, "open_update_file"))
                                                        .primary()
                                                        .small()
                                                        .icon(IconName::FolderOpen)
                                                        .clicked()
                                                {
                                                    open_update_file = true;
                                                }
                                                if ui
                                                    .button(t(lang, "open_update_folder"))
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::Folder)
                                                    .clicked()
                                                {
                                                    open_update_folder = true;
                                                }
                                            }
                                        });
                                    }

                                    section_heading(ui, t(lang, "telemetry_section"), p);
                                    let telemetry_url = boot.telemetry_url();
                                    if telemetry_url.is_empty() {
                                        ui.text(t(lang, "telemetry_not_configured"))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                    } else {
                                        if preference_toggle(
                                            ui,
                                            IconName::Cloud,
                                            t(lang, "telemetry_enabled"),
                                            telemetry_enabled && boot.telemetry_enabled(),
                                            p,
                                        ) {
                                            telemetry_enabled = !telemetry_enabled;
                                        }
                                        ui.text(t(lang, "telemetry_hint"))
                                            .text_size(10.5)
                                            .text_color(p.muted);
                                        ui.text(format!(
                                            "{}: {} · {}: {}",
                                            t(lang, "telemetry_source"),
                                            telemetry_url,
                                            t(lang, "telemetry_pending"),
                                            telemetry::pending_count()
                                        ))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                        if ui
                                            .button(t(lang, "telemetry_send_test"))
                                            .outline()
                                            .small()
                                            .disabled(!(telemetry_enabled && boot.telemetry_enabled()))
                                            .clicked()
                                        {
                                            telemetry_test_clicked = true;
                                        }
                                    }
                                    if let Some(help_url) = boot.help_url() {
                                        section_heading(ui, t(lang, "help_section"), p);
                                        ui.row().w_fill().gap(8.0).items_center().children(|ui| {
                                            ui.text(help_url)
                                                .text_size(10.5)
                                                .text_color(p.muted)
                                                .w_fill()
                                                .truncate();
                                            if ui
                                                .button(t(lang, "open_link"))
                                                .outline()
                                                .small()
                                                .clicked()
                                            {
                                                open_help_requested = true;
                                            }
                                        });
                                    }
                                }
                                if settings_tab == SettingsTab::Accounts {
                                    section_heading(ui, t(lang, "accounts"), p);
                                    if active_account.real.is_some() {
                                        ui.container(
                                            Style::column()
                                                .w_fill()
                                                .p(11.0)
                                                .gap(8.0)
                                                .bg(p.paper)
                                                .border(1.0, p.line)
                                                .rounded(11.0),
                                        )
                                        .children(|ui| {
                                            ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                                                if let Some(bitmap) =
                                                    self.ui.avatar_preview.get(&active_account.id)
                                                {
                                                    ui.container(
                                                        Style::row()
                                                            .size(44.0, 44.0)
                                                            .rounded(22.0)
                                                            .overflow_hidden(),
                                                    )
                                                    .children(|ui| {
                                                        ui.image(bitmap).size(44.0, 44.0);
                                                    });
                                                } else {
                                                    let avatar = Avatar::Initials {
                                                        initials: active_account.initials.clone(),
                                                        hue: active_account.hue,
                                                    };
                                                    draw_avatar(ui, &avatar, 44.0, p.paper, p);
                                                }
                                                ui.column().w_fill().gap(1.0).children(|ui| {
                                                    ui.text(t(lang, "account_profile"))
                                                        .text_size(10.5)
                                                        .text_color(p.muted);
                                                    ui.text(active_account.name.get(lang))
                                                        .text_size(14.0)
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(p.ink)
                                                        .truncate();
                                                    let uid = active_account
                                                        .real
                                                        .as_ref()
                                                        .map(|r| r.user_id.clone())
                                                        .unwrap_or_default();
                                                    ui.text(format!(
                                                        "{}: {}",
                                                        t(lang, "account_id_label"),
                                                        uid
                                                    ))
                                                    .text_size(10.5)
                                                    .text_color(p.muted)
                                                    .truncate();
                                                    if !active_account.avatar_url.trim().is_empty() {
                                                        ui.text(&active_account.avatar_url)
                                                            .text_size(9.5)
                                                            .text_color(p.faint)
                                                            .truncate();
                                                    }
                                                });
                                            });
                                            ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                                ui.text_input(&mut profile_name_input)
                                                    .placeholder(t(lang, "display_name"))
                                                    .small()
                                                    .w_fill();
                                                let can_save = !self.ui.profile_updating
                                                    && !profile_name_input.trim().is_empty()
                                                    && profile_name_input.trim()
                                                        != active_account.name.get(lang);
                                                if ui
                                                    .button(t(lang, "save_name"))
                                                    .outline()
                                                    .small()
                                                    .disabled(!can_save)
                                                    .clicked()
                                                {
                                                    save_profile_name = true;
                                                }
                                            });
                                            ui.row().w_fill().gap(6.0).items_center().children(|ui| {
                                                if ui
                                                    .button(t(lang, "set_avatar"))
                                                    .outline()
                                                    .small()
                                                    .icon(IconName::Camera)
                                                    .disabled(self.ui.profile_updating)
                                                    .clicked()
                                                {
                                                    choose_avatar = true;
                                                }
                                                if self.ui.profile_updating {
                                                    ui.spinner().size(12.0);
                                                }
                                            });
                                        });
                                    }
                                    ui.column().w_fill().gap(6.0).children(|ui| {
                                        for (idx, account) in accounts.iter().enumerate() {
                                            let active = idx == active_account_index;
                                            let (status_key, status_color) = match &account.status {
                                                AccountStatus::Online => {
                                                    ("status_online", p.accent_strong)
                                                }
                                                AccountStatus::Connecting => {
                                                    ("status_connecting", p.amber_ink)
                                                }
                                                AccountStatus::Offline => ("status_offline", p.muted),
                                                AccountStatus::NeedsReauth => {
                                                    ("status_needs_reauth", p.danger)
                                                }
                                            };
                                            let unread = account.unread_total();
                                            ui.container(
                                                Style::column()
                                                    .w_fill()
                                                    .p(10.0)
                                                    .gap(5.0)
                                                    .bg(if active { p.accent_soft } else { p.paper })
                                                    .border(1.0, if active { p.accent } else { p.line })
                                                    .rounded(11.0),
                                            )
                                            .children(|ui| {
                                                ui.row().w_fill().gap(10.0).items_center().children(
                                                    |ui| {
                                                        let avatar = Avatar::Initials {
                                                            initials: account.initials.clone(),
                                                            hue: account.hue,
                                                        };
                                                        draw_avatar(
                                                            ui,
                                                            &avatar,
                                                            34.0,
                                                            if active {
                                                                p.accent_soft
                                                            } else {
                                                                p.paper
                                                            },
                                                            p,
                                                        );
                                                        ui.column().w_fill().gap(2.0).children(|ui| {
                                                            ui.row()
                                                                .w_fill()
                                                                .items_center()
                                                                .gap(6.0)
                                                                .children(|ui| {
                                                                    ui.text(account.name.get(lang))
                                                                        .text_size(13.0)
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(p.ink)
                                                                        .truncate();
                                                                    if active {
                                                                        ui.container(
                                                                            Style::row()
                                                                                .h(19.0)
                                                                                .px(6.0)
                                                                                .items_center()
                                                                                .gap(3.0)
                                                                                .bg(p.accent)
                                                                                .rounded(99.0),
                                                                        )
                                                                        .children(|ui| {
                                                                            ui.icon(IconName::Check)
                                                                                .size(10.0)
                                                                                .text_color(
                                                                                    p.on_accent,
                                                                                );
                                                                            ui.text(t(
                                                                                lang,
                                                                                "active_account",
                                                                            ))
                                                                            .text_size(9.0)
                                                                            .font_weight(
                                                                                FontWeight::SEMIBOLD,
                                                                            )
                                                                            .text_color(p.on_accent);
                                                                        });
                                                                    }
                                                                    if account.demo {
                                                                        ui.text(t(
                                                                            lang,
                                                                            "demo_account",
                                                                        ))
                                                                        .text_size(9.5)
                                                                        .text_color(p.faint);
                                                                    }
                                                                });
                                                            ui.row()
                                                                .w_fill()
                                                                .items_center()
                                                                .gap(5.0)
                                                                .children(|ui| {
                                                                    ui.container(
                                                                        Style::row()
                                                                            .size(7.0, 7.0)
                                                                            .rounded(3.5)
                                                                            .bg(status_color),
                                                                    );
                                                                    ui.text(t(lang, status_key))
                                                                        .text_size(10.5)
                                                                        .text_color(status_color);
                                                                    ui.text(format!(
                                                                        "· {} {}",
                                                                        account.chats.len(),
                                                                        t(
                                                                            lang,
                                                                            "account_conversations"
                                                                        )
                                                                    ))
                                                                    .text_size(10.5)
                                                                    .text_color(p.muted)
                                                                    .truncate();
                                                                    if unread > 0 {
                                                                        ui.text(format!(
                                                                            "· {} {}",
                                                                            unread,
                                                                            t(lang, "account_unread")
                                                                        ))
                                                                        .text_size(10.5)
                                                                        .text_color(p.accent_strong)
                                                                        .truncate();
                                                                    }
                                                                });
                                                        });
                                                        ui.row().gap(2.0).items_center().children(
                                                            |ui| {
                                                                if !active
                                                                    && ui
                                                                        .button(t(
                                                                            lang,
                                                                            "switch_account",
                                                                        ))
                                                                        .outline()
                                                                        .small()
                                                                        .clicked()
                                                                {
                                                                    switch_to = Some(idx);
                                                                }
                                                                if !account.demo
                                                                    && ui
                                                                        .button(t(lang, "sync_now"))
                                                                        .ghost()
                                                                        .small()
                                                                        .clicked()
                                                                {
                                                                    sync_account =
                                                                        Some(account.id.clone());
                                                                }
                                                                if !account.demo
                                                                    && ui
                                                                        .button(t(
                                                                            lang,
                                                                            "remove_account",
                                                                        ))
                                                                        .ghost()
                                                                        .small()
                                                                        .clicked()
                                                                {
                                                                    ask_confirm = Some(
                                                                        ConfirmAction::RemoveAccount {
                                                                            index: idx,
                                                                            account_id: account
                                                                                .id
                                                                                .clone(),
                                                                        },
                                                                    );
                                                                }
                                                            },
                                                        );
                                                    },
                                                );
                                                let info = if account.demo {
                                                    t(lang, "demo_account").to_string()
                                                } else {
                                                    match account.real.as_ref() {
                                                        Some(real) => {
                                                            format!(
                                                                "{} · {}",
                                                                real.user_id, real.endpoint
                                                            )
                                                        }
                                                        None => String::new(),
                                                    }
                                                };
                                                if !info.is_empty() {
                                                    ui.text(info)
                                                        .text_size(10.0)
                                                        .text_color(p.muted)
                                                        .truncate();
                                                }
                                            });
                                        }
                                    });
                                }
                                if settings_tab == SettingsTab::Contacts {
                                    section_heading(ui, t(lang, "contacts"), p);
                                    ui.text(t(lang, "contacts_hint"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                    ui.row().w_fill().items_center().gap(8.0).children(|ui| {
                                        if self.state.active_account().real.is_some() {
                                            if ui
                                                .button(t(lang, "add_contact"))
                                                .outline()
                                                .small()
                                                .icon(IconName::UserPlus)
                                                .clicked()
                                            {
                                                open_contacts = true;
                                            }
                                        } else {
                                            ui.text(t(lang, "group_real_only"))
                                                .text_size(10.5)
                                                .text_color(p.muted);
                                        }
                                    });
                                }
                                if settings_tab == SettingsTab::Tags {
                                    section_heading(ui, t(lang, "tag_management"), p);
                                    ui.text(t(lang, "tag_management_hint"))
                                        .text_size(10.5)
                                        .text_color(p.muted);
                                    if tag_rows.is_empty() {
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .p(10.0)
                                                .bg(p.paper)
                                                .border(1.0, p.line)
                                                .rounded(10.0),
                                        )
                                        .children(|ui| {
                                            ui.text(t(lang, "no_tags_yet"))
                                                .text_size(11.0)
                                                .text_color(p.muted);
                                        });
                                    } else {
                                        ui.column().w_fill().gap(5.0).children(|ui| {
                                            for (key, tag, count, unread) in &tag_rows {
                                                if editing_tag.as_deref() == Some(key.as_str()) {
                                                    ui.container(
                                                        Style::column()
                                                            .w_fill()
                                                            .p(10.0)
                                                            .gap(4.0)
                                                            .bg(p.paper)
                                                            .border(1.0, p.accent)
                                                            .rounded(10.0),
                                                    )
                                                    .children(|ui| {
                                                        let resp = ui
                                                            .text_input(&mut tag_edit_input)
                                                            .small()
                                                            .w_fill()
                                                            .autofocus()
                                                            .response();
                                                        if resp.submitted() || resp.lost_focus() {
                                                            tag_edit_finished = Some((
                                                                key.clone(),
                                                                tag_edit_input.trim().to_string(),
                                                            ));
                                                        }
                                                        ui.text(t(lang, "edit_save_hint"))
                                                            .text_size(9.5)
                                                            .text_color(p.faint);
                                                    });
                                                } else {
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .p(9.0)
                                                            .gap(8.0)
                                                            .items_center()
                                                            .bg(p.paper)
                                                            .border(1.0, p.line)
                                                            .rounded(10.0),
                                                    )
                                                    .children(|ui| {
                                                        ui.container(
                                                            Style::row()
                                                                .h(23.0)
                                                                .px(8.0)
                                                                .items_center()
                                                                .bg(p.accent_soft)
                                                                .rounded(7.0),
                                                        )
                                                        .children(|ui| {
                                                            ui.text(tag.get(lang))
                                                                .text_size(11.5)
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(p.accent_strong);
                                                        });
                                                        ui.text(format!(
                                                            "{} {} · {} {}",
                                                            count,
                                                            pick(lang, "会话", "chats"),
                                                            unread,
                                                            pick(lang, "未读", "unread")
                                                        ))
                                                        .text_size(10.5)
                                                        .text_color(p.muted)
                                                        .w_fill()
                                                        .truncate();
                                                        if ui
                                                            .button(t(lang, "rename"))
                                                            .ghost()
                                                            .small()
                                                            .clicked()
                                                        {
                                                            rename_clicked = Some(key.clone());
                                                        }
                                                        if ui
                                                            .button(t(lang, "delete"))
                                                            .ghost()
                                                            .small()
                                                            .clicked()
                                                        {
                                                            ask_confirm =
                                                                Some(ConfirmAction::DeleteTag {
                                                                    tag: key.clone(),
                                                                });
                                                        }
                                                    });
                                                }
                                            }
                                        });
                                    }
                                }
                                ui.container(Style::row().w_fill().h(1.0).bg(p.line));
                                ui.text(&settings_about_line)
                                    .text_size(11.5)
                                    .text_color(p.muted);
                                ui.text(t(lang, "saved_accounts_hint"))
                                    .text_size(10.5)
                                    .text_color(p.faint);

                                ui.row().w_fill().justify_end().children(|ui| {
                                    if ui.button(t(lang, "close")).outline().small().clicked() {
                                        close = true;
                                    }
                                });
                            });
                        });
                    });
                });

            if let Some(path) = download_dir_to_load {
                if path.is_dir() {
                    download_dir = path.to_string_lossy().to_string();
                }
            }
            if let Some(path) = sound_to_load {
                if crate::audio::validate_wav(&path).is_ok() {
                    notify_sound_path = path.to_string_lossy().to_string();
                } else {
                    self.toast_later(t(lang, "sound_invalid"), IconName::Info);
                }
            }
            if choose_download_folder {
                let current = platform::resolve_download_dir(&download_dir);
                let _ = std::fs::create_dir_all(&current);
                ui.show_file_dialog(
                    "download-folder",
                    FileDialog::open_folder()
                        .title(t(lang, "choose_folder"))
                        .directory(current),
                );
            }
            if reset_download_folder {
                download_dir.clear();
            }
            if choose_sound {
                let mut dialog = FileDialog::open_file()
                    .title(t(lang, "sound_choose"))
                    .filter("WAV", &["wav"]);
                if !notify_sound_path.trim().is_empty() {
                    if let Some(parent) = std::path::Path::new(&notify_sound_path).parent() {
                        dialog = dialog.directory(parent);
                    }
                }
                ui.show_file_dialog("sound-file", dialog);
            }
            if reset_sound {
                notify_sound_path.clear();
            }
            if preview_sound {
                let kind = notify_sound_kind.clone();
                let custom = notify_sound_path.clone();
                if !custom.trim().is_empty()
                    && crate::audio::validate_wav(std::path::Path::new(&custom)).is_err()
                {
                    self.toast_later(t(lang, "sound_invalid"), IconName::Info);
                } else {
                    let _ = std::thread::Builder::new()
                        .name("restsend-sound-preview".into())
                        .spawn(move || {
                            if let Err(error) = crate::audio::play_notification_sound(&kind, &custom) {
                                eprintln!("restsend-desktop: sound preview failed: {error}");
                            }
                        });
                }
            }
            if open_download_folder {
                let dir = platform::resolve_download_dir(&download_dir);
                if let Err(error) = std::fs::create_dir_all(&dir) {
                    self.toast_later(
                        format!("{}: {error}", t(lang, "open_folder")),
                        IconName::Info,
                    );
                } else {
                    open_path_external(ui, &dir);
                }
            }
            if check_update_clicked {
                let url = bootstrap::load().update_url().to_string();
                if url.is_empty() {
                    self.toast_later(t(lang, "update_not_configured"), IconName::Info);
                } else {
                    self.ui.update_checking = true;
                    self.ui.update_error = None;
                    self.ui.update_uptodate = false;
                    if let Some(service) = &self.service {
                        service.check_update(&url, true);
                    }
                }
            }
            if download_update_clicked {
                if let Some((info, _)) = self.ui.update_available.clone() {
                    self.ui.update_downloading = true;
                    self.ui.update_error = None;
                    if let Some(service) = &self.service {
                        service.download_update(info);
                    }
                }
            }
            if open_update_file {
                if let Some(pending) = &self.ui.update_downloaded {
                    open_path_external(ui, std::path::Path::new(&pending.path));
                }
            }
            if open_update_folder {
                let dir = update::downloads_dir();
                let _ = std::fs::create_dir_all(&dir);
                open_path_external(ui, &dir);
            }
            if telemetry_test_clicked {
                if telemetry::record_manual_test() {
                    self.toast_later(t(lang, "telemetry_queued"), IconName::Check);
                } else {
                    self.toast_later(t(lang, "telemetry_disabled"), IconName::Info);
                }
            }
            if open_help_requested {
                if let Some(url) = bootstrap::load().help_url() {
                    open_url_external(ui, url);
                }
            }
            let mut settings_changed = false;
            if self.download_dir != download_dir {
                self.download_dir = download_dir;
                settings_changed = true;
                self.toast_later(t(lang, "directory_changed"), IconName::Check);
            }
            if self.notify_sound != notify_sound {
                self.notify_sound = notify_sound;
                settings_changed = true;
            }
            if self.notify_sound_kind != notify_sound_kind {
                self.notify_sound_kind = notify_sound_kind;
                settings_changed = true;
            }
            if self.notify_sound_path != notify_sound_path {
                self.notify_sound_path = notify_sound_path;
                settings_changed = true;
            }
            if self.telemetry_enabled != telemetry_enabled {
                self.telemetry_enabled = telemetry_enabled;
                telemetry::update_enabled(telemetry_enabled);
                settings_changed = true;
                telemetry::record(
                    "telemetry_toggled",
                    serde_json::json!({"enabled": telemetry_enabled}),
                );
            }
            if self.update_auto_check != update_auto_check {
                self.update_auto_check = update_auto_check;
                settings_changed = true;
                if update_auto_check {
                    let url = bootstrap::load().update_url().to_string();
                    if !url.is_empty() && !self.ui.update_checking && !self.ui.update_downloading {
                        self.ui.update_checking = true;
                        self.ui.update_error = None;
                        if let Some(service) = &self.service {
                            service.check_update(&url, false);
                        }
                    }
                }
            }
            if settings_changed {
                self.persist();
            }
            self.ui.settings_tab = settings_tab;
            self.ui.profile_name_input = profile_name_input;
            if save_profile_name {
                if let Some(service) = &self.service {
                    service.update_profile(
                        &active_account.id,
                        Some(self.ui.profile_name_input.trim().to_string()),
                        None,
                    );
                    self.ui.profile_updating = true;
                }
            }
            if let Some(path) = avatar_to_load {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(bitmap) = decode_bitmap(&bytes) {
                        self.ui
                            .avatar_preview
                            .insert(active_account.id.clone(), bitmap);
                    }
                }
                if let Some(service) = &self.service {
                    service.update_profile(&active_account.id, None, Some(path));
                    self.ui.profile_updating = true;
                }
            }
            if choose_avatar {
                ui.show_file_dialog(
                    "avatar-file",
                    FileDialog::open_file().title(t(lang, "set_avatar")),
                );
            }
            if let Some(theme) = set_theme {
                self.state.theme = theme;
                self.persist();
            }
            if let Some(lang) = set_lang {
                self.state.lang = lang;
                self.persist();
            }
            if search_shortcut != orig_search_shortcut || select_shortcut != orig_select_shortcut {
                self.search_shortcut = search_shortcut;
                self.select_shortcut = select_shortcut;
                self.persist();
            }
            if let Some(path) = bg_to_load {
                match std::fs::read(&path)
                    .ok()
                    .and_then(|bytes| decode_bitmap(&bytes).ok())
                {
                    Some(bitmap) => {
                        self.chat_background_path = path.to_string_lossy().to_string();
                        self.chat_bg_source = Some(bitmap.clone());
                        self.chat_bg_cover = Some(bitmap);
                        self.chat_bg_cover_size = (0, 0);
                        self.persist();
                    }
                    None => {
                        self.pending_toasts
                            .push((t(lang, "background_failed").to_string(), IconName::Info));
                    }
                }
            }
            if choose_background {
                ui.show_file_dialog(
                    "chat-bg",
                    FileDialog::open_file().title(t(lang, "choose_image")),
                );
            }
            self.ui.settings_tag_input = tag_edit_input;
            if let Some(key) = rename_clicked {
                self.ui.settings_tag_edit = Some(key.clone());
                self.ui.settings_tag_input = key;
            }
            if let Some((old, new)) = tag_edit_finished {
                if !new.is_empty() && new != old {
                    self.rename_tag_across_chats(&old, &new);
                    ui.toast(t(lang, "tag_renamed"));
                }
                self.ui.settings_tag_edit = None;
                self.ui.settings_tag_input.clear();
            }
            if open_contacts {
                self.ui.settings_open = false;
                self.ui.contacts_open = true;
                self.ui.profile_mode = false;
                self.ui.contact_busy = false;
                self.ui.contact_result = None;
                self.ui.contact_error = None;
            }
            if let Some(index) = switch_to {
                self.switch_account_ui(index);
            }
            if let Some(account_id) = sync_account {
                if let Some(service) = &self.service {
                    service.sync_now(&account_id);
                }
                ui.toast(t(lang, "syncing"));
            }
            if close {
                self.ui.settings_open = false;
                self.ui.confirm = None;
                self.ui.settings_tag_edit = None;
                self.ui.settings_tag_input.clear();
            }
            if let Some(action) = ask_confirm {
                self.ui.confirm = Some(action);
            }
        }
}
