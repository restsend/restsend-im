use super::*;

impl DesktopApp {
    pub(super) fn join_group_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let mut topic_id = self.ui.join_topic_id.clone();
            let mut message = self.ui.join_message.clone();
            let mut close = false;
            let mut lookup = false;
            let mut join = false;
            let busy = self.ui.join_busy;
            let lookup_result = self.ui.join_lookup.clone();
            let error = self.ui.join_error.clone();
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
                                ui.text(t(lang, "find_group"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                    close = true;
                                }
                            });
                        ui.text(t(lang, "find_group_tip"))
                            .text_size(11.5)
                            .text_color(p.muted);
                        form_field(ui, t(lang, "group_id"), &mut topic_id, false, p);
                        form_field(ui, t(lang, "join_message"), &mut message, false, p);
                        if let Some((name, members)) = lookup_result {
                            ui.container(
                                Style::column()
                                    .w_fill()
                                    .gap(2.0)
                                    .p(10.0)
                                    .bg(p.surface2)
                                    .border(1.0, p.line)
                                    .rounded(10.0),
                            )
                            .children(|ui| {
                                ui.text(name)
                                    .text_size(13.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                ui.text(format!(
                                    "{} · {} {}",
                                    t(lang, "group_chat"),
                                    members,
                                    t(lang, "members")
                                ))
                                .text_size(11.0)
                                .text_color(p.muted);
                            });
                        }
                        if let Some(error) = &error {
                            ui.text(error).text_size(11.5).text_color(p.danger);
                        }
                        let can_submit = !topic_id.trim().is_empty() && !busy;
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
                                if ui
                                    .button(t(lang, "group_lookup"))
                                    .outline()
                                    .small()
                                    .disabled(!can_submit)
                                    .clicked()
                                {
                                    lookup = true;
                                }
                                if ui
                                    .button(t(lang, "join_group"))
                                    .primary()
                                    .small()
                                    .disabled(!can_submit)
                                    .loading(busy)
                                    .clicked()
                                {
                                    join = true;
                                }
                            });
                    });
                });
            self.ui.join_topic_id = topic_id;
            self.ui.join_message = message;
            if close && !busy {
                self.ui.join_open = false;
                self.ui.join_error = None;
            }
            let account_id = self.state.active_account().id.clone();
            if lookup && !busy && !self.ui.join_topic_id.trim().is_empty() {
                self.ui.join_busy = true;
                self.ui.join_error = None;
                if let Some(service) = &self.service {
                    service.lookup_topic(&account_id, self.ui.join_topic_id.trim());
                }
            } else if join && !busy && !self.ui.join_topic_id.trim().is_empty() {
                self.ui.join_busy = true;
                self.ui.join_error = None;
                if let Some(service) = &self.service {
                    service.join_topic(
                        &account_id,
                        self.ui.join_topic_id.trim(),
                        self.ui.join_message.trim(),
                    );
                }
            }
        }
}
