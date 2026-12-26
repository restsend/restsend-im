use super::*;
use crate::preview::link;
use crate::preview::markdown::MarkdownCache;

pub(super) fn reaction_icon(kind: ReactionKind) -> IconName {
    match kind {
        ReactionKind::Like => IconName::ThumbsUp,
        ReactionKind::Love => IconName::Heart,
        ReactionKind::Star => IconName::Star,
        ReactionKind::Check => IconName::Check,
        ReactionKind::Smile => IconName::Smile,
        ReactionKind::Eye => IconName::Eye,
    }
}

pub(super) fn message_row(
    ui: &mut Ui<'_>,
    messages: &[Message],
    index: usize,
    chat: &Chat,
    message_index: &HashMap<String, usize>,
    p: &Palette,
    lang: Lang,
    voice: &VoiceUi,
    images: &HashMap<String, Bitmap>,
    markdown_cache: &mut MarkdownCache,
    link_cache: &mut link::TextLinkCache,
    link_state: &link::LinkState,
    bot_pending: &HashSet<(String, String)>,
    bot_errors: &HashMap<String, String>,
    is_demo: bool,
    selecting: bool,
    selected: bool,
    toggle_select: &mut Option<String>,
    actions: &mut Vec<MsgAction>,
) {
    let message = &messages[index];
    match &message.kind {
        MessageKind::Divider { label } => {
            ui.row().w_fill().py(6.0).justify_center().children(|ui| {
                ui.container(
                    Style::row()
                        .h(24.0)
                        .px(10.0)
                        .items_center()
                        .bg(p.surface.mix(p.chat_bg, 0.25))
                        .border(1.0, p.line)
                        .rounded(99.0),
                )
                .children(|ui| {
                    ui.text(label.get(lang)).text_size(10.5).text_color(p.muted);
                });
            });
            return;
        }
        MessageKind::Recalled => {
            let name = if message.from == Sender::Me {
                t(lang, "you").to_string()
            } else {
                message.sender_name(lang).to_string()
            };
            let label = match lang {
                Lang::Zh => format!("{name} 撤回了一条消息"),
                Lang::En => format!("{name} recalled a message"),
            };
            ui.row().w_fill().py(6.0).justify_center().children(|ui| {
                ui.container(
                    Style::row()
                        .h(24.0)
                        .px(10.0)
                        .items_center()
                        .bg(p.surface.mix(p.chat_bg, 0.34))
                        .border(1.0, p.line)
                        .rounded(99.0),
                )
                .children(|ui| {
                    ui.text(label).text_size(10.5).text_color(p.muted);
                });
            });
            return;
        }
        _ => {}
    }

    let is_me = message.from == Sender::Me;
    let is_agent = message.from == Sender::Agent;
    let wide = matches!(
        message.kind,
        MessageKind::Run(_) | MessageKind::Approval(_) | MessageKind::BotCard(_)
    );
    let picker_open = chat.picker_for.as_deref() == Some(message.id.as_str());
    let allow_react = (is_demo || is_me) && !selecting;

    if is_me {
        ui.container(
            Style::row()
                .w_fill()
                .px(20.0)
                .py(4.0)
                .justify_end()
                .gap(8.0)
                .items_start(),
        )
        .children(|ui| {
            if selecting {
                ui.container(Style::row().pt(21.0)).children(|ui| {
                    if select_mark(ui, selected, p) {
                        *toggle_select = Some(message.id.clone());
                    }
                });
            }
            let hover_prev = ui.local("msg-hover", || false);
            let (_, body) = ui
                .container(Style::column().items_end().max_w(520.0).gap(0.0))
                .children_with_response(|ui| {
                    let target = if (hover_prev || picker_open) && !selecting {
                        1.0
                    } else {
                        0.0
                    };
                    let anim = ui.animate_with("msg-actions", target, action_motion());
                    message_bubble(
                        ui,
                        messages,
                        index,
                        chat,
                        message_index,
                        p,
                        lang,
                        voice,
                        images,
                        markdown_cache,
                        link_cache,
                        link_state,
                        bot_pending,
                        bot_errors,
                        actions,
                    );
                    if !wide {
                        message_extras(
                            ui,
                            message,
                            p,
                            lang,
                            true,
                            picker_open,
                            allow_react,
                            hover_prev,
                            anim,
                            actions,
                        );
                    }
                });
            let hovered = body.hovered();
            if hover_prev != hovered {
                ui.local_mut("msg-hover", || false, |v| *v = hovered);
                ui.request_repaint();
            }
        });
    } else {
        ui.row()
            .w_fill()
            .px(20.0)
            .py(4.0)
            .gap(8.0)
            .items_start()
            .children(|ui| {
                if selecting {
                    ui.container(Style::row().pt(21.0)).children(|ui| {
                        if select_mark(ui, selected, p) {
                            *toggle_select = Some(message.id.clone());
                        }
                    });
                }
                let ring = p.chat_bg;
                ui.container(Style::row().pt(20.0)).children(|ui| {
                    let avatar = match message.from {
                        Sender::Agent => Avatar::Agent,
                        _ => Avatar::Initials {
                            initials: message
                                .sender
                                .clone()
                                .map(|s| {
                                    L::new(
                                        s.zh.chars()
                                            .next()
                                            .map(|c| c.to_string())
                                            .unwrap_or_default(),
                                        s.en.chars()
                                            .next()
                                            .map(|c| c.to_string())
                                            .unwrap_or_default(),
                                    )
                                })
                                .unwrap_or_else(|| l("?", "?")),
                            hue: message.hue,
                        },
                    };
                    draw_avatar(ui, &avatar, 30.0, ring, p);
                });
                let hover_prev = ui.local("msg-hover", || false);
                let (_, body) = ui
                    .container(
                        Style::column()
                            .max_w(if wide { 580.0 } else { 520.0 })
                            .w_fill()
                            .items_start()
                            .gap(0.0),
                    )
                    .children_with_response(|ui| {
                        let target = if (hover_prev || picker_open) && !selecting {
                            1.0
                        } else {
                            0.0
                        };
                        let anim = ui.animate_with("msg-actions", target, action_motion());
                        if is_agent {
                            ui.row()
                                .h(18.0)
                                .items_center()
                                .gap(5.0)
                                .mx(4.0)
                                .children(|ui| {
                                    ui.text(message.sender_name(lang))
                                        .text_size(11.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.agent_ink);
                                    agent_badge(ui, lang, p);
                                    ui.text(&message.time).text_size(11.0).text_color(p.muted);
                                });
                        } else if let Some(sender) = &message.sender {
                            ui.row()
                                .h(19.0)
                                .items_center()
                                .gap(5.0)
                                .mx(4.0)
                                .children(|ui| {
                                    ui.text(sender.get(lang))
                                        .text_size(11.5)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.sender_color(&message.id));
                                });
                        }
                        message_bubble(
                            ui,
                            messages,
                            index,
                            chat,
                            message_index,
                            p,
                            lang,
                            voice,
                            images,
                            markdown_cache,
                            link_cache,
                            link_state,
                            bot_pending,
                            bot_errors,
                            actions,
                        );
                        if !wide && !is_agent {
                            message_extras(
                                ui,
                                message,
                                p,
                                lang,
                                false,
                                picker_open,
                                allow_react,
                                hover_prev,
                                anim,
                                actions,
                            );
                        }
                    });
                let hovered = body.hovered();
                if hover_prev != hovered {
                    ui.local_mut("msg-hover", || false, |v| *v = hovered);
                    ui.request_repaint();
                }
            });
    }
}

pub(super) fn action_motion() -> cpui::Motion {
    // Brief, restrained fade for the per-message action row.
    cpui::Motion::new(0.12).cubic_bezier(0.2, 0.0, 0.0, 1.0)
}

pub(super) fn select_mark(ui: &mut Ui<'_>, selected: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(22.0, 22.0)
                .items_center()
                .justify_center()
                .rounded(11.0)
                .bg(if selected { p.accent } else { p.paper })
                .border(1.0, if selected { p.accent } else { p.line_strong }),
        )
        .children_with_response(|ui| {
            if selected {
                ui.icon(IconName::Check).size(13.0).text_color(p.on_accent);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

pub(super) fn bubble_style(me: bool, p: &Palette) -> Style {
    if me {
        Style::column()
            .bg(p.mine)
            .border(1.0, p.mine_line)
            .rounded(16.0)
            .rounded_tr(5.0)
    } else {
        Style::column()
            .bg(p.paper)
            .border(1.0, p.line)
            .rounded(16.0)
            .rounded_tl(5.0)
    }
}

pub(super) fn bot_template_colors(template: BotCardTemplate, p: &Palette) -> (Color, Color, Color) {
    match template {
        BotCardTemplate::Neutral => (p.paper, p.line, p.muted),
        BotCardTemplate::Blue => (p.agent_soft, p.agent_line, p.agent_ink),
        BotCardTemplate::Green => (p.accent_soft, p.accent, p.accent_strong),
        BotCardTemplate::Orange => (p.amber_wash, p.amber_line, p.amber),
        BotCardTemplate::Red => (
            p.danger.alpha(if p.is_dark { 0.16 } else { 0.08 }),
            p.danger.alpha(0.36),
            p.danger,
        ),
        BotCardTemplate::Teal => (p.accent_soft2, p.accent, p.accent_strong),
    }
}

fn push_preview_actions(
    actions: &mut Vec<MsgAction>,
    preview_actions: Vec<crate::preview::PreviewAction>,
) {
    actions.extend(preview_actions.into_iter().map(MsgAction::Preview));
}

fn markdown_view(
    ui: &mut Ui<'_>,
    cache: &mut MarkdownCache,
    markdown: &str,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<MsgAction>,
) {
    let mut preview_actions = Vec::new();
    crate::preview::markdown::render_markdown(ui, cache, markdown, p, lang, &mut preview_actions);
    push_preview_actions(actions, preview_actions);
}

pub(super) fn message_bubble(
    ui: &mut Ui<'_>,
    messages: &[Message],
    index: usize,
    chat: &Chat,
    message_index: &HashMap<String, usize>,
    p: &Palette,
    lang: Lang,
    voice: &VoiceUi,
    images: &HashMap<String, Bitmap>,
    markdown_cache: &mut MarkdownCache,
    link_cache: &mut link::TextLinkCache,
    link_state: &link::LinkState,
    bot_pending: &HashSet<(String, String)>,
    bot_errors: &HashMap<String, String>,
    actions: &mut Vec<MsgAction>,
) {
    let message = &messages[index];
    let _ = index;
    let is_me = message.from == Sender::Me;
    match &message.kind {
        MessageKind::Text { text } => {
            let resolved_quote: Option<(L, L)> = message.quote.as_ref().map(|quote| {
                if let Some(original) = quote
                    .reply_id
                    .as_deref()
                    .and_then(|id| message_index.get(id))
                    .and_then(|&index| chat.messages.get(index))
                {
                    let sender = match original.from {
                        Sender::Me => l("我", "Me"),
                        _ => original
                            .sender
                            .clone()
                            .unwrap_or_else(|| quote.sender.clone()),
                    };
                    let preview = original
                        .plain_text(lang)
                        .or_else(|| match &original.kind {
                            MessageKind::Image(_) => {
                                Some(pick(lang, "[图片]", "[Image]").to_string())
                            }
                            MessageKind::Voice(_) => {
                                Some(pick(lang, "[语音]", "[Voice]").to_string())
                            }
                            MessageKind::File(card) => Some(format!(
                                "{} {}",
                                pick(lang, "[文件]", "[File]"),
                                card.name.get(lang)
                            )),
                            MessageKind::Recalled => {
                                Some(pick(lang, "消息已撤回", "Message recalled").to_string())
                            }
                            MessageKind::Run(_) => {
                                Some(pick(lang, "Agent 运行结果", "Agent run result").to_string())
                            }
                            MessageKind::Approval(_) => {
                                Some(pick(lang, "审批请求", "Approval request").to_string())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| quote.text.get(lang).to_string());
                    (sender, L::same(preview))
                } else {
                    (quote.sender.clone(), quote.text.clone())
                }
            });
            let mut style = bubble_style(is_me, p)
                .px(12.0)
                .pt(8.0)
                .pb(6.0)
                .gap(4.0)
                .max_w(500.0);
            if message.quote.is_some() {
                style = style.gap(0.0);
            }
            ui.container(style).children(|ui| {
                if let Some((quote_sender, quote_text)) = &resolved_quote {
                    ui.container(
                        Style::row()
                            .self_stretch()
                            .max_w(470.0)
                            .gap(0.0)
                            .bg(p.quote_bg)
                            .rounded(6.0)
                            .mb(6.0)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.container(Style::row().w(3.0).h(36.0).bg(p.accent));
                        ui.column()
                            .px(8.0)
                            .py(4.0)
                            .gap(0.0)
                            .max_w(420.0)
                            .children(|ui| {
                                ui.text(quote_sender.get(lang))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent_strong)
                                    .truncate();
                                ui.text(quote_text.get(lang))
                                    .text_size(11.5)
                                    .text_color(p.ink2)
                                    .truncate();
                            });
                    });
                }
                let mut preview_actions = Vec::new();
                link::render_linkified_text(
                    ui,
                    text.get(lang),
                    13.5,
                    p.ink,
                    p,
                    link_cache,
                    &mut preview_actions,
                );
                push_preview_actions(actions, preview_actions);
                if !(message.from == Sender::Agent) {
                    ui.row().self_end().items_center().gap(4.0).children(|ui| {
                        ui.text(&message.time)
                            .text_size(10.0)
                            .text_color(p.muted)
                            .tabular_nums(true);
                        message_status_ui(ui, message, is_me, p, lang, actions);
                    });
                }
            });
        }
        MessageKind::Markdown { text } => {
            let md = text.get(lang);
            ui.container(
                bubble_style(is_me, p)
                    .w_fill()
                    .max_w(520.0)
                    .px(12.0)
                    .pt(9.0)
                    .pb(6.0)
                    .gap(4.0),
            )
            .children(|ui| {
                markdown_view(ui, markdown_cache, md, p, lang, actions);
                ui.row().self_end().items_center().gap(4.0).children(|ui| {
                    ui.text(&message.time)
                        .text_size(10.0)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    message_status_ui(ui, message, is_me, p, lang, actions);
                });
            });
        }
        MessageKind::BotCard(card) => {
            let (card_bg, card_border, accent_fg) = bot_template_colors(card.template, p);
            let resolved = card.resolved.as_ref();
            let fields = &card.fields;
            let actions_defs = &card.actions;
            let markdown = card.markdown.get(lang);
            let subtitle = card.subtitle.as_ref();
            let footer = card.footer.as_ref();
            let title = card.title.get(lang);
            let template_tag = match card.template {
                BotCardTemplate::Blue => Some(pick(lang, "通知", "INFO")),
                BotCardTemplate::Green => Some(pick(lang, "成功", "SUCCESS")),
                BotCardTemplate::Orange => Some(pick(lang, "待处理", "ACTION")),
                BotCardTemplate::Red => Some(pick(lang, "高风险", "ALERT")),
                BotCardTemplate::Teal => Some(pick(lang, "自动化", "AUTOMATION")),
                BotCardTemplate::Neutral => None,
            };
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(card_bg)
                    .border(1.0, card_border)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_start().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(accent_fg.alpha(if p.is_dark { 0.18 } else { 0.12 }))
                            .border(1.0, card_border)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Zap).size(17.0).text_color(accent_fg);
                    });
                    ui.column().w_fill().gap(2.0).children(|ui| {
                        ui.row().w_fill().items_center().gap(6.0).children(|ui| {
                            ui.text(t(lang, "bot_agent_label"))
                                .text_size(9.5)
                                .font_weight(FontWeight::BOLD)
                                .letter_spacing(0.8)
                                .text_color(accent_fg);
                            if let Some(tag) = template_tag {
                                ui.text(tag)
                                    .text_size(9.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted);
                            }
                        });
                        if !title.is_empty() {
                            ui.text(title)
                                .text_size(15.0)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.ink)
                                .w_fill()
                                .truncate();
                        }
                        if let Some(subtitle) = subtitle {
                            ui.text(subtitle.get(lang))
                                .text_size(11.0)
                                .text_color(p.muted)
                                .w_fill()
                                .truncate();
                        }
                    });
                });
                if !markdown.trim().is_empty() {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .p(10.0)
                            .gap(3.0)
                            .bg(p.paper.alpha(if p.is_dark { 0.55 } else { 0.72 }))
                            .border(1.0, p.line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        markdown_view(ui, markdown_cache, markdown, p, lang, actions);
                    });
                }
                if !fields.is_empty() {
                    ui.column().w_fill().gap(5.0).children(|ui| {
                        for field in fields {
                            ui.row().w_fill().items_start().gap(8.0).children(|ui| {
                                ui.text(field.label.get(lang))
                                    .text_size(10.5)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted)
                                    .w(96.0)
                                    .truncate();
                                ui.text(field.value.get(lang))
                                    .text_size(11.5)
                                    .text_color(p.ink)
                                    .w_fill();
                            });
                        }
                    });
                }
                if let Some(resolved) = resolved {
                    ui.row().w_fill().items_center().gap(6.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .size(22.0, 22.0)
                                .items_center()
                                .justify_center()
                                .bg(accent_fg.alpha(if p.is_dark { 0.20 } else { 0.13 }))
                                .rounded(11.0),
                        )
                        .children(|ui| {
                            ui.icon(IconName::Check).size(12.0).text_color(accent_fg);
                        });
                        ui.text(t(lang, "bot_action_done"))
                            .text_size(11.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(accent_fg);
                        ui.text(resolved.get(lang))
                            .text_size(11.0)
                            .text_color(p.ink2)
                            .w_fill()
                            .truncate();
                    });
                } else if !actions_defs.is_empty() {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(6.0)
                        .gap_y(6.0)
                        .children(|ui| {
                            for action in actions_defs {
                                let pending = !bot_pending.is_empty()
                                    && bot_pending.iter().any(|(mid, aid)| {
                                        mid == &message.id && aid == &action.id
                                    });
                                let label = if pending {
                                    t(lang, "bot_pending")
                                } else {
                                    action.label.get(lang)
                                };
                                let is_link = action.action_type == "url" && action.url.is_some();
                                let button = ui.button(label);
                                let button = match action.style.as_str() {
                                    "primary" => button.primary(),
                                    "danger" => button.danger(),
                                    _ => button.outline(),
                                };
                                let button = button.small().loading(pending).disabled(pending);
                                let button = if is_link {
                                    button.icon(IconName::ArrowUpRight)
                                } else {
                                    button
                                };
                                if button.clicked() {
                                    actions.push(MsgAction::BotAction {
                                        message_id: message.id.clone(),
                                        action_id: action.id.clone(),
                                        value: action.value.clone(),
                                    });
                                }
                            }
                        });
                    if !bot_errors.is_empty() {
                        for action in actions_defs {
                            if let Some(error) =
                                bot_errors.get(&format!("{}:{}", message.id, action.id))
                            {
                                ui.text(format!("{}: {error}", t(lang, "bot_action_failed")))
                                    .text_size(10.5)
                                    .text_color(p.danger);
                            }
                        }
                    }
                }
                if let Some(footer) = footer {
                    ui.container(Style::row().w_fill().h(1.0).bg(card_border));
                    ui.text(footer.get(lang))
                        .text_size(10.0)
                        .text_color(p.muted);
                }
                ui.row().self_end().items_center().gap(4.0).children(|ui| {
                    ui.text(&message.time)
                        .text_size(10.0)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    message_status_ui(ui, message, is_me, p, lang, actions);
                });
            });
        }
        MessageKind::Run(card) => {
            let title = card.title.get(lang);
            let summary = card.summary.get(lang);
            let stat = card.stat.get(lang);
            let chips = &card.chips;
            let artifact = card.artifact.as_ref();
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(p.agent_wash)
                    .border(1.0, p.agent_line)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(p.agent_soft)
                            .border(1.0, p.agent_line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Sparkle)
                            .size(17.0)
                            .text_color(p.agent_ink);
                    });
                    ui.column().w_fill().gap(1.0).children(|ui| {
                        ui.text(t(lang, "agent_run"))
                            .text_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(0.9)
                            .text_color(p.agent_ink);
                        ui.text(title)
                            .text_size(14.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate();
                    });
                    ui.container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .gap(4.0)
                            .items_center()
                            .bg(p.accent_soft)
                            .rounded(99.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Check)
                            .size(12.0)
                            .text_color(p.accent_strong);
                        ui.text(t(lang, "run_done"))
                            .text_size(10.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent_strong);
                    });
                });
                ui.text(summary).text_size(12.5).text_color(p.ink2);
                if !chips.is_empty() {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(6.0)
                        .gap_y(6.0)
                        .children(|ui| {
                            for chip in chips {
                                ui.container(
                                    Style::row()
                                        .h(24.0)
                                        .px(8.0)
                                        .items_center()
                                        .bg(p.paper)
                                        .border(1.0, p.agent_line)
                                        .rounded(7.0),
                                )
                                .children(|ui| {
                                    ui.text(chip.get(lang))
                                        .text_size(10.5)
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.ink2);
                                });
                            }
                        });
                }
                if let Some(artifact) = artifact {
                    let name = artifact.name.get(lang);
                    let glyph_bg = match artifact.glyph {
                        FileGlyph::Green => p.accent_soft,
                        FileGlyph::Violet => p.agent_soft,
                    };
                    let glyph_fg = match artifact.glyph {
                        FileGlyph::Green => p.accent_strong,
                        FileGlyph::Violet => p.agent_ink,
                    };
                    let icon = match artifact.glyph {
                        FileGlyph::Green => IconName::Table,
                        FileGlyph::Violet => IconName::FileText,
                    };
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .h(50.0)
                                .px(9.0)
                                .gap(10.0)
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
                                    .bg(glyph_bg)
                                    .rounded(9.0),
                            )
                            .children(|ui| {
                                ui.icon(icon).size(16.0).text_color(glyph_fg);
                            });
                            ui.column().w_fill().gap(1.0).children(|ui| {
                                ui.text(name)
                                    .text_size(12.0)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .truncate();
                                ui.text(artifact.meta.get(lang))
                                    .text_size(10.5)
                                    .text_color(p.muted)
                                    .truncate();
                            });
                            ui.text(if lang == Lang::Zh { "查看" } else { "Open" })
                                .text_size(11.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.muted);
                            ui.icon(IconName::ArrowUpRight)
                                .size(13.0)
                                .text_color(p.muted);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if resp.clicked() {
                        actions.push(MsgAction::Artifact(name.to_string()));
                    }
                }
                ui.text(stat).text_size(10.5).text_color(p.muted);
            });
        }
        MessageKind::Approval(card) => {
            let pending = card.state == ApprovalState::Pending;
            let approved = card.state == ApprovalState::Approved;
            let title_key = if pending || approved {
                "approval_title"
            } else {
                "approval_title_denied"
            };
            let kicker_key = if pending {
                "waiting_approval"
            } else if approved {
                "approved_title"
            } else {
                "denied_title"
            };
            let pill_text = if pending {
                t(lang, "waiting_approval")
            } else if approved {
                t(lang, "approved_title")
            } else {
                t(lang, "denied_title")
            };
            ui.container(
                Style::column()
                    .w_fill()
                    .max_w(560.0)
                    .p(14.0)
                    .gap(9.0)
                    .bg(p.amber_wash)
                    .border(1.0, p.amber_line)
                    .rounded(16.0)
                    .rounded_tl(5.0),
            )
            .children(|ui| {
                ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                    ui.container(
                        Style::row()
                            .size(34.0, 34.0)
                            .items_center()
                            .justify_center()
                            .bg(p.amber_soft)
                            .border(1.0, p.amber_line)
                            .rounded(11.0),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Shield).size(17.0).text_color(p.amber_ink);
                    });
                    ui.column().w_fill().gap(1.0).children(|ui| {
                        ui.text(t(lang, kicker_key))
                            .text_size(9.5)
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(0.8)
                            .text_color(p.amber_ink);
                        ui.text(t(lang, title_key))
                            .text_size(14.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate();
                    });
                    ui.container(
                        Style::row()
                            .h(22.0)
                            .px(8.0)
                            .items_center()
                            .bg(if pending { p.paper } else { p.surface2 })
                            .border(1.0, if pending { p.amber_line } else { p.line })
                            .rounded(99.0),
                    )
                    .children(|ui| {
                        ui.text(pill_text)
                            .text_size(10.0)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if pending { p.amber_ink } else { p.muted });
                    });
                });
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(10.0)
                        .gap(3.0)
                        .bg(p.paper)
                        .border(1.0, p.amber_line)
                        .rounded(11.0),
                )
                .children(|ui| {
                    ui.text(t(lang, "request_action"))
                        .text_size(9.5)
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(0.55)
                        .text_color(p.muted);
                    ui.text(card.action.get(lang))
                        .text_size(12.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink);
                    ui.text(card.scope.get(lang))
                        .text_size(11.0)
                        .text_color(p.muted);
                });
                if pending {
                    ui.row()
                        .w_fill()
                        .flex_wrap()
                        .gap_x(8.0)
                        .gap_y(6.0)
                        .items_center()
                        .children(|ui| {
                            if ui.button(t(lang, "approve")).primary().small().clicked() {
                                actions.push(MsgAction::Approve(message.id.clone()));
                            }
                            if ui.button(t(lang, "deny")).ghost().small().clicked() {
                                actions.push(MsgAction::Deny(message.id.clone()));
                            }
                            ui.container(Style::row().w_fill());
                            ui.icon(IconName::Shield).size(12.0).text_color(p.muted);
                            ui.text(t(lang, "approval_note"))
                                .text_size(10.5)
                                .text_color(p.muted);
                        });
                } else {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .items_center()
                            .gap(7.0)
                            .pt(8.0)
                            .border(1.0, p.amber_line)
                            .rounded_t(0.0),
                    )
                    .children(|ui| {
                        ui.icon(if approved {
                            IconName::Check
                        } else {
                            IconName::Close
                        })
                        .size(14.0)
                        .text_color(if approved {
                            p.accent_strong
                        } else {
                            p.muted
                        });
                        ui.text(t(
                            lang,
                            if approved {
                                "approved_body"
                            } else {
                                "denied_body"
                            },
                        ))
                        .text_size(11.5)
                        .text_color(p.ink2);
                    });
                }
            });
        }
        MessageKind::Image(card) => {
            let (inner_w, inner_h) = match images.get(&message.id).map(|b| b.size()) {
                Some((width, height)) => {
                    let w = width.max(1) as f32;
                    let h = height.max(1) as f32;
                    let scale = (336.0 / w).min(240.0 / h).min(2.0);
                    ((w * scale).round().max(48.0), (h * scale).round().max(48.0))
                }
                None if matches!(card.source, ImageSource::DemoLanding) => (336.0, 198.0),
                None => (336.0, 150.0),
            };
            let style = bubble_style(is_me, p).p(5.0).pb(6.0).w(inner_w + 10.0);
            ui.container(style).children(|ui| {
                let (_, image_response) = ui
                    .container(
                        Style::column()
                            .w(inner_w)
                            .h(inner_h)
                            .rounded(11.0)
                            .overflow_hidden()
                            .border(1.0, p.line),
                    )
                    .children_with_response(|ui| {
                        let shown = if let Some(bitmap) = images.get(&message.id) {
                            ui.image(bitmap).size(inner_w, inner_h);
                            true
                        } else {
                            false
                        };
                        if !shown {
                            match &card.source {
                                ImageSource::DemoLanding => {
                                    paint_landing_canvas(ui);
                                }
                                ImageSource::Remote(_) => {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center()
                                            .bg(p.surface2),
                                    )
                                    .children(|ui| {
                                        ui.icon(IconName::Image).size(28.0).text_color(p.faint);
                                    });
                                }
                                ImageSource::File(_) | ImageSource::Unavailable => {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center()
                                            .bg(p.surface2),
                                    )
                                    .children(|ui| {
                                        ui.text(t(lang, "image_placeholder"))
                                            .text_size(12.0)
                                            .text_color(p.muted);
                                    });
                                }
                            }
                        }
                    });
                let openable = matches!(card.source, ImageSource::File(_) | ImageSource::Remote(_));
                if openable && image_response.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if openable && image_response.clicked() {
                    actions.push(MsgAction::Preview(
                        crate::preview::PreviewAction::OpenImage(message.id.clone()),
                    ));
                }
                let caption = card.caption.get(lang);
                ui.column()
                    .w_fill()
                    .px(7.0)
                    .pt(if caption.trim().is_empty() { 3.0 } else { 7.0 })
                    .gap(2.0)
                    .children(|ui| {
                        if !caption.trim().is_empty() {
                            ui.text(caption).text_size(12.5).text_color(p.ink);
                        }
                        ui.row()
                            .w_fill()
                            .justify_end()
                            .items_center()
                            .gap(4.0)
                            .children(|ui| {
                                ui.text(&message.time)
                                    .text_size(10.0)
                                    .text_color(p.muted)
                                    .tabular_nums(true);
                                message_status_ui(ui, message, is_me, p, lang, actions);
                            });
                    });
            });
        }
        MessageKind::File(card) => {
            let source = &card.source;
            let (_, resp) = ui
                .container(bubble_style(is_me, p).w(318.0).p(10.0).gap(4.0))
                .children_with_response(|ui| {
                    ui.row().w_fill().items_center().gap(10.0).children(|ui| {
                        ui.container(
                            Style::row()
                                .size(38.0, 38.0)
                                .items_center()
                                .justify_center()
                                .bg(p.amber_soft)
                                .border(1.0, p.amber_line)
                                .rounded(10.0),
                        )
                        .children(|ui| {
                            ui.icon(IconName::FileText)
                                .size(18.0)
                                .text_color(p.amber_ink);
                        });
                        ui.column().w_fill().gap(1.0).children(|ui| {
                            ui.text(card.name.get(lang))
                                .text_size(12.0)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .truncate();
                            let hint = match source {
                                FileSource::Local(path) if path.exists() => {
                                    pick(lang, "点击打开", "Click to open")
                                }
                                FileSource::Remote { .. } => {
                                    pick(lang, "点击下载并打开", "Click to download and open")
                                }
                                _ => pick(lang, "文件不可用", "File unavailable"),
                            };
                            ui.text(format!("{} · {}", card.size.get(lang), hint))
                                .text_size(10.0)
                                .text_color(p.muted)
                                .truncate();
                        });
                        ui.icon(IconName::ArrowUpRight)
                            .size(14.0)
                            .text_color(p.muted);
                    });
                    ui.row()
                        .w_fill()
                        .justify_end()
                        .items_center()
                        .gap(4.0)
                        .children(|ui| {
                            ui.text(&message.time)
                                .text_size(10.0)
                                .text_color(p.muted)
                                .tabular_nums(true);
                            message_status_ui(ui, message, is_me, p, lang, actions);
                        });
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                actions.push(MsgAction::OpenFile(message.id.clone()));
            }
        }
        MessageKind::Voice(card) => {
            let playing = voice.playing(&message.id);
            let progress = voice.progress(&message.id, card.duration_secs);
            let played_bars = (progress * card.waveform.len() as f32).ceil() as usize;
            let current =
                (progress * card.duration_secs as f32).min(card.duration_secs as f32) as u32;
            let waveform = card.waveform.clone();
            let duration = card.duration_secs;
            let msg_id = message.id.clone();
            ui.container(bubble_style(is_me, p).px(12.0).pt(8.0).pb(6.0).gap(2.0))
                .children(|ui| {
                    ui.row().gap(9.0).items_center().children(|ui| {
                        let (_, play_resp) = ui
                            .container(
                                Style::row()
                                    .size(34.0, 34.0)
                                    .items_center()
                                    .justify_center()
                                    .bg(p.accent)
                                    .rounded(17.0),
                            )
                            .children_with_response(|ui| {
                                ui.icon(if playing {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                })
                                .size(15.0)
                                .text_color(p.on_accent);
                            });
                        if play_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if play_resp.clicked() {
                            actions.push(MsgAction::Voice(msg_id.clone(), duration));
                        }
                        ui.canvas(136.0, 30.0).paint(move |paint| {
                            let (w, h) = paint.size();
                            let n = waveform.len().max(1);
                            let gap = 2.0;
                            let bar = ((w - gap * (n as f32 - 1.0)) / n as f32).max(1.5);
                            for (i, level) in waveform.iter().enumerate() {
                                let bh = (level.clamp(0.15, 1.0) * h).max(4.0);
                                let x = i as f32 * (bar + gap);
                                let color = if i < played_bars {
                                    paint.theme().accent
                                } else {
                                    paint.theme().border_strong
                                };
                                paint.rounded(
                                    cpui::Rect::new(x, (h - bh) / 2.0, bar, bh),
                                    bar / 2.0,
                                    color,
                                );
                            }
                        });
                        ui.text(format!(
                            "{}:{:02} / {}:{:02}",
                            current / 60,
                            current % 60,
                            duration / 60,
                            duration % 60
                        ))
                        .text_size(10.5)
                        .text_color(p.muted)
                        .tabular_nums(true);
                    });
                    ui.row().self_end().items_center().gap(4.0).children(|ui| {
                        ui.text(&message.time)
                            .text_size(10.0)
                            .text_color(p.muted)
                            .tabular_nums(true);
                        message_status_ui(ui, message, is_me, p, lang, actions);
                    });
                });
        }
        MessageKind::Divider { .. } | MessageKind::Recalled => {}
    }
    if let Some(url) = link::card_url_for_message_cached(link_cache, message) {
        let mut preview_actions = Vec::new();
        link::render_card_for_url(ui, link_state, &url, p, lang, &mut preview_actions);
        push_preview_actions(actions, preview_actions);
    }
}

pub(super) fn message_status_ui(
    ui: &mut Ui<'_>,
    message: &Message,
    is_me: bool,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<MsgAction>,
) {
    if !is_me {
        return;
    }
    match message.status {
        Some(MessageStatus::Sending) => {
            let (_, resp) = ui
                .container(
                    Style::row()
                        .size(15.0, 15.0)
                        .items_center()
                        .justify_center(),
                )
                .children_with_response(|ui| {
                    ui.spinner().size(12.0);
                });
            ui.tooltip(&resp, t(lang, "sending"));
        }
        Some(MessageStatus::Failed) => {
            let (_, resp) = ui
                .container(
                    Style::row()
                        .size(16.0, 16.0)
                        .items_center()
                        .justify_center(),
                )
                .children_with_response(|ui| {
                    ui.container(Style::row().size(9.0, 9.0).rounded(4.5).bg(p.danger));
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            ui.tooltip(&resp, t(lang, "send_failed_retry"));
            if resp.clicked() {
                actions.push(MsgAction::Retry(message.id.clone()));
            }
        }
        _ => {
            let read = message.status == Some(MessageStatus::Read);
            ui.icon(IconName::Check).size(12.0).text_color(if read {
                p.accent_strong
            } else {
                p.muted
            });
            ui.icon(IconName::Check).size(12.0).text_color(if read {
                p.accent_strong
            } else {
                p.muted
            });
        }
    }
}

pub(super) fn message_extras(
    ui: &mut Ui<'_>,
    message: &Message,
    p: &Palette,
    lang: Lang,
    align_end: bool,
    picker_open: bool,
    allow_react: bool,
    hovered: bool,
    anim: f32,
    actions: &mut Vec<MsgAction>,
) {
    let row_style = if align_end {
        Style::row().w_fill().justify_end()
    } else {
        Style::row().w_fill()
    };
    let show_actions = (hovered || picker_open) && anim > 0.02;
    ui.container(
        row_style
            .flex_wrap()
            .gap_x(5.0)
            .gap_y(4.0)
            .items_center()
            .pt(5.0)
            .px(2.0)
            .min_h(29.0),
    )
    .children(|ui| {
        // Reaction chips are part of the message and stay visible. The action
        // icons (react / reply / copy / recall) fade in only while hovered.
        for reaction in &message.reactions {
            let mine = reaction.mine;
            let kind = reaction.kind;
            let icon = reaction_icon(kind);
            let (_, resp) = ui
                .container(
                    Style::row()
                        .h(24.0)
                        .px(8.0)
                        .gap(4.0)
                        .items_center()
                        .bg(if mine { p.accent_soft } else { p.paper })
                        .border(1.0, if mine { p.accent } else { p.line })
                        .rounded(99.0),
                )
                .children_with_response(|ui| {
                    ui.icon(icon).size(13.0).text_color(if mine {
                        p.accent_strong
                    } else {
                        p.ink2
                    });
                    ui.text(reaction.count)
                        .text_size(10.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if mine { p.accent_strong } else { p.ink2 });
                });
            if resp.hovered() && allow_react {
                ui.set_cursor(CursorIcon::Pointer);
            }
            ui.tooltip(&resp, kind.label(lang));
            if resp.clicked() && allow_react {
                actions.push(MsgAction::React(message.id.clone(), kind));
            }
        }

        if show_actions {
            ui.container(
                Style::row()
                    .gap(5.0)
                    .items_center()
                    .opacity(anim.clamp(0.0, 1.0)),
            )
            .children(|ui| {
                if allow_react
                    && mini_icon_button(
                        ui,
                        IconName::Smile,
                        t(lang, "add_reaction"),
                        p,
                        picker_open,
                    )
                {
                    actions.push(MsgAction::Picker(message.id.clone()));
                }
                let can_react_block =
                    !matches!(message.kind, MessageKind::Run(_) | MessageKind::Approval(_));
                if can_react_block
                    && mini_icon_button(ui, IconName::Quote, t(lang, "reply_tip"), p, false)
                {
                    actions.push(MsgAction::Reply(message.id.clone()));
                }
                if !matches!(
                    message.kind,
                    MessageKind::Run(_) | MessageKind::Approval(_) | MessageKind::Recalled
                ) && mini_icon_button(ui, IconName::Copy, t(lang, "copy_tip"), p, false)
                {
                    actions.push(MsgAction::Copy(message.id.clone()));
                }
                if message.from == Sender::Me
                    && mini_icon_button(ui, IconName::Undo, t(lang, "recall_tip"), p, false)
                {
                    actions.push(MsgAction::Recall(message.id.clone()));
                }
            });
        }
    });

    if picker_open && allow_react {
        ui.container(
            if align_end {
                Style::row().w_fill().justify_end()
            } else {
                Style::row().w_fill()
            }
            .pt(4.0),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .h(34.0)
                    .px(6.0)
                    .gap(2.0)
                    .items_center()
                    .bg(p.paper)
                    .border(1.0, p.line)
                    .rounded(12.0),
            )
            .children(|ui| {
                for kind in ReactionKind::ALL {
                    let (_, resp) = ui
                        .container(
                            Style::row()
                                .size(28.0, 28.0)
                                .items_center()
                                .justify_center()
                                .rounded(8.0),
                        )
                        .children_with_response(|ui| {
                            ui.icon(reaction_icon(kind)).size(15.0).text_color(p.ink2);
                        });
                    if resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&resp, kind.label(lang));
                    if resp.clicked() {
                        actions.push(MsgAction::React(message.id.clone(), kind));
                    }
                }
            });
        });
    }
}
