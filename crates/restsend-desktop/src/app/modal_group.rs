use super::*;

impl DesktopApp {
    pub(super) fn participant_options(&self) -> Vec<(String, String)> {
            let lang = self.state.lang;
            let me = self
                .state
                .active_account()
                .real
                .as_ref()
                .map(|r| r.user_id.clone())
                .unwrap_or_default();
            let mut map: BTreeMap<String, String> = BTreeMap::new();
            if let Some(account) = self.state.accounts.get(self.state.active_account) {
                for chat in &account.chats {
                    match chat.kind {
                        ChatKind::Direct => {
                            if let Some((a, b)) = chat.topic_id.split_once(':') {
                                let peer = if a == me {
                                    Some(b)
                                } else if b == me {
                                    Some(a)
                                } else {
                                    None
                                };
                                if let Some(peer) = peer.filter(|p| !p.is_empty() && *p != me) {
                                    map.entry(peer.to_string())
                                        .or_insert_with(|| chat.display_name(lang).to_string());
                                }
                            }
                        }
                        ChatKind::Group | ChatKind::Agent => {
                            if let Some(members) = self.ui.member_lists.get(&chat.topic_id) {
                                for member in members {
                                    if !member.user_id.is_empty() && member.user_id != me {
                                        map.entry(member.user_id.clone())
                                            .or_insert_with(|| member.name.get(lang).to_string());
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for account in &self.state.accounts {
                if let Some(real) = &account.real {
                    if !real.user_id.is_empty() && real.user_id != me {
                        map.entry(real.user_id.clone())
                            .or_insert_with(|| account.name.get(lang).to_string());
                    }
                }
            }
            if let Some(user) = &self.ui.contact_result {
                if !user.user_id.is_empty() && user.user_id != me {
                    map.entry(user.user_id.clone()).or_insert_with(|| {
                        if user.name.trim().is_empty() || user.name == user.user_id {
                            user.user_id.clone()
                        } else {
                            user.name.clone()
                        }
                    });
                }
            }
            for id in &self.ui.group_members {
                let id = id.trim();
                if !id.is_empty() && id != me {
                    map.entry(id.to_string()).or_insert_with(|| id.to_string());
                }
            }
            map.into_iter()
                .map(|(id, name)| {
                    let label = if name == id {
                        id.clone()
                    } else {
                        format!("{name} · {id}")
                    };
                    (id, label)
                })
                .collect()
        }

    pub(super) fn group_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let mut name = self.ui.group_name.clone();
            let mut members = self.ui.group_members.clone();
            let mut created_member: Option<String> = None;
            let options = self.participant_options();
            let mut close = false;
            let mut submit = false;
            let error = self.ui.group_error.clone();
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
                                ui.text(t(lang, "new_group"))
                                    .text_size(18.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                    close = true;
                                }
                            });
                        form_field(ui, t(lang, "group_name"), &mut name, false, p);
                        ui.column().w_fill().gap(4.0).children(|ui| {
                            ui.text(t(lang, "group_participants"))
                                .text_size(11.0)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.ink2);
                            ui.multi_combobox(&mut members, &options)
                                .placeholder(t(lang, "group_participants_placeholder"))
                                .creatable(&mut created_member)
                                .w_fill()
                                .small();
                            ui.text(t(lang, "group_participants_hint"))
                                .text_size(10.0)
                                .text_color(p.muted);
                        });
                        if let Some(error) = &error {
                            ui.text(error).text_size(11.5).text_color(p.danger);
                        }
                        ui.row()
                            .w_fill()
                            .items_center()
                            .justify_end()
                            .gap(8.0)
                            .pt(6.0)
                            .children(|ui| {
                                if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                    close = true;
                                }
                                if ui
                                    .button(t(lang, "create_group"))
                                    .primary()
                                    .small()
                                    .clicked()
                                {
                                    submit = true;
                                }
                            });
                    });
                });
            if let Some(id) = created_member {
                let id = id.trim().to_string();
                if !id.is_empty() && !members.contains(&id) {
                    members.push(id);
                }
            }
            self.ui.group_name = name;
            self.ui.group_members = members;
            if close {
                self.ui.group_open = false;
                self.ui.group_error = None;
            }
            if submit {
                let account_id = self.state.active_account().id.clone();
                let me = self
                    .state
                    .active_account()
                    .real
                    .as_ref()
                    .map(|r| r.user_id.clone())
                    .unwrap_or_default();
                let is_real = self.state.active_account().real.is_some();
                let mut member_list = Vec::new();
                if !me.is_empty() {
                    member_list.push(me.clone());
                }
                for id in &self.ui.group_members {
                    let id = id.trim();
                    if !id.is_empty() && id != me && !member_list.iter().any(|existing| existing == id)
                    {
                        member_list.push(id.to_string());
                    }
                }
                if !is_real {
                    self.ui.group_error = Some(t(lang, "group_real_only").to_string());
                } else if self.ui.group_name.trim().is_empty() || member_list.len() < 2 {
                    self.ui.group_error = Some(t(lang, "group_required").to_string());
                } else if let Some(service) = &self.service {
                    service.create_group(&account_id, self.ui.group_name.trim(), member_list);
                    self.ui.group_open = false;
                    self.ui.group_error = None;
                    self.ui.group_name.clear();
                    self.ui.group_members.clear();
                }
            }
        }
}
