use super::*;

impl DesktopApp {
    pub(super) fn confirm_modal(&mut self, ui: &mut Ui<'_>, p: &Palette) {
            let lang = self.state.lang;
            let Some(action) = self.ui.confirm.clone() else {
                return;
            };
            let (title, icon, detail, confirm_label, danger) = match &action {
                ConfirmAction::ClearMessages {
                    account_id,
                    chat_id,
                    ..
                } => {
                    let name = self
                        .state
                        .accounts
                        .iter()
                        .find(|a| a.id == *account_id)
                        .and_then(|a| a.chat(chat_id))
                        .map(|c| c.display_name(lang).to_string())
                        .unwrap_or_default();
                    (
                        t(lang, "clear_messages_confirm").to_string(),
                        IconName::Eraser,
                        format!("{} · {}", name, t(lang, "clear_messages_detail")),
                        t(lang, "clear_messages").to_string(),
                        true,
                    )
                }
                ConfirmAction::DeleteConversation {
                    account_id,
                    chat_id,
                    ..
                } => {
                    let name = self
                        .state
                        .accounts
                        .iter()
                        .find(|a| a.id == *account_id)
                        .and_then(|a| a.chat(chat_id))
                        .map(|c| c.display_name(lang).to_string())
                        .unwrap_or_default();
                    (
                        t(lang, "delete_chat_confirm").to_string(),
                        IconName::Trash,
                        format!("{} · {}", name, t(lang, "delete_chat_detail")),
                        t(lang, "delete_chat").to_string(),
                        true,
                    )
                }
                ConfirmAction::RemoveAccount { index, account_id } => {
                    let name = self
                        .state
                        .accounts
                        .get(*index)
                        .filter(|a| a.id == *account_id)
                        .or_else(|| self.state.accounts.iter().find(|a| a.id == *account_id))
                        .map(|a| a.name.get(lang).to_string())
                        .unwrap_or_default();
                    (
                        t(lang, "remove_account_title").to_string(),
                        IconName::Trash,
                        format!("{} · {}", name, t(lang, "remove_account_detail")),
                        t(lang, "remove_account_confirm").to_string(),
                        true,
                    )
                }
                ConfirmAction::DeleteTag { tag } => {
                    let label = self
                        .state
                        .active_account()
                        .chats
                        .iter()
                        .find_map(|c| c.tag.as_ref().filter(|t| t.zh == *tag))
                        .map(|t| t.get(lang).to_string())
                        .unwrap_or_else(|| tag.clone());
                    (
                        t(lang, "delete_tag_confirm").to_string(),
                        IconName::Trash,
                        format!("{} · {}", label, t(lang, "delete_tag_detail")),
                        t(lang, "delete").to_string(),
                        true,
                    )
                }
                ConfirmAction::RemoveContact { user_id, .. } => (
                    t(lang, "remove_contact_confirm").to_string(),
                    IconName::UserMinus,
                    format!("{} · {}", user_id, t(lang, "remove_contact_detail")),
                    t(lang, "remove_contact").to_string(),
                    true,
                ),
                ConfirmAction::RemoveMember { user_id, .. } => (
                    t(lang, "remove_member_confirm").to_string(),
                    IconName::UserMinus,
                    format!("{} · {}", user_id, t(lang, "remove_member_detail")),
                    t(lang, "remove").to_string(),
                    true,
                ),
                ConfirmAction::DismissGroup {
                    account_id,
                    chat_id,
                    ..
                } => {
                    let name = self
                        .state
                        .accounts
                        .iter()
                        .find(|a| a.id == *account_id)
                        .and_then(|a| a.chat(chat_id))
                        .map(|c| c.display_name(lang).to_string())
                        .unwrap_or_default();
                    (
                        t(lang, "dismiss_group_confirm").to_string(),
                        IconName::Trash,
                        format!("{} · {}", name, t(lang, "dismiss_group_detail")),
                        t(lang, "dismiss_group").to_string(),
                        true,
                    )
                }
                ConfirmAction::LeaveGroup {
                    account_id,
                    chat_id,
                    ..
                } => {
                    let name = self
                        .state
                        .accounts
                        .iter()
                        .find(|a| a.id == *account_id)
                        .and_then(|a| a.chat(chat_id))
                        .map(|c| c.display_name(lang).to_string())
                        .unwrap_or_default();
                    (
                        t(lang, "leave_group_confirm").to_string(),
                        IconName::Alert,
                        format!("{} · {}", name, t(lang, "leave_group_detail")),
                        t(lang, "leave_group").to_string(),
                        true,
                    )
                }
                ConfirmAction::BotAction {
                    title,
                    detail,
                    label,
                    danger,
                    ..
                } => (
                    t(lang, "bot_action_confirm_title").to_string(),
                    IconName::Zap,
                    format!("{} · {}", title, detail),
                    label.clone(),
                    *danger,
                ),
                ConfirmAction::RemoveBackground => (
                    t(lang, "remove_background_confirm").to_string(),
                    IconName::Image,
                    t(lang, "remove_background_detail").to_string(),
                    t(lang, "remove_image").to_string(),
                    false,
                ),
            };
            let scrim = if p.is_dark {
                Color::hex(0x000000).alpha(0.5)
            } else {
                Color::hex(0x081512).alpha(0.24)
            };
            let mut confirmed = false;
            let mut cancelled = false;
            ui.overlay(Place::Fill)
                .fill()
                .bg(scrim)
                .items_center()
                .justify_center()
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w(400.0)
                            .p(20.0)
                            .gap(12.0)
                            .bg(p.surface)
                            .border(1.0, p.line)
                            .rounded(18.0)
                            .shadow(32.0, 12.0, p.shadow),
                    )
                    .children(|ui| {
                        ui.row().w_fill().gap(10.0).items_start().children(|ui| {
                            ui.container(
                                Style::row()
                                    .size(34.0, 34.0)
                                    .items_center()
                                    .justify_center()
                                    .bg(if danger {
                                        p.danger.alpha(0.12)
                                    } else {
                                        p.accent_soft
                                    })
                                    .rounded(10.0),
                            )
                            .children(|ui| {
                                ui.icon(icon).size(17.0).text_color(if danger {
                                    p.danger
                                } else {
                                    p.accent_strong
                                });
                            });
                            ui.column().w_fill().gap(4.0).children(|ui| {
                                ui.text(title)
                                    .text_size(15.0)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink);
                                ui.text(detail).text_size(11.5).text_color(p.muted);
                            });
                            if icon_tip_button(ui, IconName::Close, t(lang, "close"), p) {
                                cancelled = true;
                            }
                        });
                        ui.row()
                            .w_fill()
                            .justify_end()
                            .gap(8.0)
                            .pt(4.0)
                            .children(|ui| {
                                if ui.button(t(lang, "cancel")).ghost().small().clicked() {
                                    cancelled = true;
                                }
                                let button = ui.button(confirm_label).small();
                                let button = if danger {
                                    button.danger()
                                } else {
                                    button.primary()
                                };
                                if button.clicked() {
                                    confirmed = true;
                                }
                            });
                    });
                });
            if cancelled {
                self.ui.confirm = None;
                return;
            }
            if confirmed {
                self.ui.confirm = None;
                self.execute_confirm(ui, action);
            }
        }
}
