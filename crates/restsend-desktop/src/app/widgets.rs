use super::*;

pub(super) fn tag_badge_colors(label: &str, p: &Palette) -> (Color, Color, Color) {
    let seed = label.bytes().fold(0u32, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(u32::from(b))
    });
    let idx = (seed % 5) as usize;
    if p.is_dark {
        match idx {
            0 => (
                Color::hex(0x17342c),
                Color::hex(0x76ccb2),
                Color::hex(0x4fb497),
            ),
            1 => (
                Color::hex(0x2c2415),
                Color::hex(0xe7bd76),
                Color::hex(0xe2b15a),
            ),
            2 => (
                Color::hex(0x211d36),
                Color::hex(0xbcaff7),
                Color::hex(0xa696f0),
            ),
            3 => (
                Color::hex(0x1c2a3a),
                Color::hex(0x9fc2ef),
                Color::hex(0x6ea4df),
            ),
            _ => (
                Color::hex(0x2d2327),
                Color::hex(0xf0a6b8),
                Color::hex(0xdf7d96),
            ),
        }
    } else {
        match idx {
            0 => (
                Color::hex(0xe2f0ea),
                Color::hex(0x135b49),
                Color::hex(0x1d7a63),
            ),
            1 => (
                Color::hex(0xfbf3e2),
                Color::hex(0x85550f),
                Color::hex(0xa86e16),
            ),
            2 => (
                Color::hex(0xf0edfb),
                Color::hex(0x5644ae),
                Color::hex(0x6756c4),
            ),
            3 => (
                Color::hex(0xe8f1fc),
                Color::hex(0x2e5d9c),
                Color::hex(0x4b82c4),
            ),
            _ => (
                Color::hex(0xfbeaf0),
                Color::hex(0xa64766),
                Color::hex(0xd06b8a),
            ),
        }
    }
}

pub(super) fn tag_pill(ui: &mut Ui<'_>, label: &str, p: &Palette) {
    let (bg, fg, dot) = tag_badge_colors(label, p);
    ui.container(
        Style::row()
            .h(20.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .bg(bg)
            .rounded(6.0),
    )
    .children(|ui| {
        ui.container(Style::row().size(5.0, 5.0).rounded(2.5).bg(dot));
        ui.text(label)
            .text_size(9.5)
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg);
    });
}

pub(super) fn source_pill(ui: &mut Ui<'_>, source: &str, lang: Lang, p: &Palette) {
    let label = source_display_label(source, lang);
    if label.is_empty() {
        return;
    }
    ui.container(
        Style::row()
            .h(18.0)
            .px(5.0)
            .items_center()
            .bg(p.accent_soft)
            .rounded(5.0),
    )
    .children(|ui| {
        ui.text(label)
            .text_size(9.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.accent_strong);
    });
}

pub(super) fn list_tab_bar(
    ui: &mut Ui<'_>,
    p: &Palette,
    lang: Lang,
    active: ListTab,
    chats: u32,
    contacts: u32,
) -> Option<ListTab> {
    let mut clicked = None;
    ui.row()
        .w_fill()
        .px(12.0)
        .pt(12.0)
        .gap(4.0)
        .children(|ui| {
            for (tab, icon, label, count) in [
                (
                    ListTab::Chats,
                    IconName::MessageSquare,
                    t(lang, "messages"),
                    chats,
                ),
                (
                    ListTab::Contacts,
                    IconName::User,
                    t(lang, "contacts"),
                    contacts,
                ),
            ] {
                let selected = tab == active;
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .h(34.0)
                            .px(10.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(9.0)
                            .bg(if selected { p.accent_soft } else { p.surface }),
                    )
                    .children_with_response(|ui| {
                        ui.icon(icon)
                            .size(14.0)
                            .text_color(if selected { p.accent_strong } else { p.muted });
                        ui.text(label)
                            .text_size(12.0)
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if selected { p.accent_strong } else { p.ink2 });
                        if count > 0 {
                            ui.text(count)
                                .text_size(9.5)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if selected { p.accent_strong } else { p.muted })
                                .tabular_nums(true);
                        }
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() && !selected {
                    clicked = Some(tab);
                }
            }
        });
    clicked
}

pub(super) fn sidebar_item(
    ui: &mut Ui<'_>,
    icon: IconName,
    label: &str,
    count: u32,
    active: bool,
    p: &Palette,
) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(32.0)
                .px(8.0)
                .gap(7.0)
                .items_center()
                .rounded(8.0)
                .bg(if active { p.accent_soft } else { p.surface }),
        )
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(14.0)
                .text_color(if active { p.accent_strong } else { p.muted });
            ui.text(label)
                .text_size(11.5)
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { p.accent_strong } else { p.ink2 })
                .w_fill()
                .truncate();
            if count > 0 {
                ui.text(count)
                    .text_size(10.0)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { p.accent_strong } else { p.muted })
                    .tabular_nums(true);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

pub(super) fn rail_icon_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(36.0, 36.0)
                .items_center()
                .justify_center()
                .rounded(11.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon).size(18.0).text_color(p.rail_ink.alpha(0.64));
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

pub(super) fn paint_centered_text(
    p: &mut Painter<'_>,
    font: Font,
    text: &str,
    cx: f32,
    cy: f32,
    color: Color,
) {
    let width = p.measure(font, text);
    let top = cy - font.size * 0.56;
    p.text(font, (cx - width / 2.0, top), text, color);
}

pub(super) fn paint_gradient_circle(
    p: &mut Painter<'_>,
    rect: cpui::Rect,
    radius: f32,
    a: Color,
    b: Color,
    stops: &[ColorStop],
) {
    p.fill_gradient(rect, radius, GradientShape::Linear(145.0), stops);
    let _ = (a, b);
}

pub(super) fn account_initial(account: &Account, lang: Lang) -> &str {
    account.initials.get(lang)
}

pub(super) fn draw_account_avatar(
    p: &mut Painter<'_>,
    account: &Account,
    active: bool,
    unread: u32,
    pending: u32,
    palette: &Palette,
) {
    let (start, end, text_color) = palette.hue(account.hue);
    if active {
        p.rounded(
            cpui::Rect::new(1.0, 1.0, 44.0, 44.0),
            15.0,
            Color::hex(0xcdebdf),
        );
    }
    let rect = cpui::Rect::new(4.0, 4.0, 38.0, 38.0);
    paint_gradient_circle(
        p,
        rect,
        13.0,
        start,
        end,
        &[ColorStop::new(start, 0.0), ColorStop::new(end, 1.0)],
    );
    let name = account_initial(account, Lang::Zh);
    let initial = if name.chars().count() <= 2 && !name.is_ascii() {
        account
            .initials
            .zh
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into())
    } else {
        name.to_string()
    };
    let initial = if account.initials.zh.is_ascii() {
        account.initials.zh.clone()
    } else {
        initial
    };
    let font = Font::ui(14.0).weight(FontWeight::SEMIBOLD);
    paint_centered_text(p, font, &initial, 23.0, 23.0, text_color);

    if pending > 0 {
        p.circle((9.0, 9.0), 5.0, 0.0, palette.rail);
        p.rounded(
            cpui::Rect::new(5.5, 5.5, 7.0, 7.0),
            3.5,
            Color::hex(0xe8b25e),
        );
    }
    if unread > 0 {
        p.circle((37.0, 37.0), 10.0, 0.0, palette.rail);
        p.rounded(
            cpui::Rect::new(28.0, 28.0, 18.0, 18.0),
            9.0,
            Color::hex(0xe9b35d),
        );
        let label = if unread > 99 {
            "99+".to_string()
        } else {
            unread.to_string()
        };
        paint_centered_text(
            p,
            Font::ui(9.0).weight(FontWeight::BOLD),
            &label,
            37.0,
            37.0,
            Color::hex(0x2a1a02),
        );
    }
}

pub(super) fn draw_avatar(ui: &mut Ui<'_>, avatar: &Avatar, size: f32, ring: Color, p: &Palette) {
    let avatar = avatar.clone();
    let p = *p;
    ui.canvas(size, size).paint(move |paint| {
        draw_avatar_painter(paint, &avatar, size, ring, &p);
    });
}

pub(super) fn draw_avatar_painter(
    p: &mut Painter<'_>,
    avatar: &Avatar,
    size: f32,
    ring: Color,
    palette: &Palette,
) {
    match avatar {
        Avatar::Agent => {
            let (a, b) = palette.agent_gradient();
            paint_gradient_circle(
                p,
                cpui::Rect::new(0.0, 0.0, size, size),
                size / 2.0,
                a,
                b,
                &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
            );
            let pad = size * 0.28;
            p.icon(
                IconName::Sparkle,
                cpui::Rect::new(pad, pad, size - pad * 2.0, size - pad * 2.0),
                Color::hex(0xf8f6ff),
            );
        }
        Avatar::Initials { initials, hue } => {
            let (a, b, text_color) = palette.hue(*hue);
            paint_gradient_circle(
                p,
                cpui::Rect::new(0.0, 0.0, size, size),
                size / 2.0,
                a,
                b,
                &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
            );
            let text = if initials.zh.is_ascii() {
                initials.zh.as_str()
            } else {
                initials
                    .zh
                    .chars()
                    .next()
                    .map(|_| initials.zh.as_str())
                    .unwrap_or("?")
            };
            let font = Font::ui((size * 0.31).max(9.0)).weight(FontWeight::SEMIBOLD);
            paint_centered_text(p, font, text, size / 2.0, size / 2.0, text_color);
        }
        Avatar::Group { members } => {
            let circle = size * 0.56;
            let positions = [
                (0.0, size * 0.12),
                (size - circle, 0.0),
                ((size - circle) * 0.5, size - circle),
            ];
            for (idx, member) in members.iter().take(3).enumerate() {
                let (x, y) = positions[idx];
                let (a, b, text_color) = palette.hue(member.hue);
                let ring_rect = cpui::Rect::new(x - 1.5, y - 1.5, circle + 3.0, circle + 3.0);
                p.rounded(ring_rect, (circle + 3.0) / 2.0, ring);
                let rect = cpui::Rect::new(x, y, circle, circle);
                paint_gradient_circle(
                    p,
                    rect,
                    circle / 2.0,
                    a,
                    b,
                    &[ColorStop::new(a, 0.0), ColorStop::new(b, 1.0)],
                );
                let text = member
                    .initials
                    .zh
                    .chars()
                    .next()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into());
                let font = Font::ui((circle * 0.38).max(7.0)).weight(FontWeight::SEMIBOLD);
                paint_centered_text(
                    p,
                    font,
                    &text,
                    x + circle / 2.0,
                    y + circle / 2.0,
                    text_color,
                );
            }
        }
    }
}

pub(super) fn chat_menu_items(ui: &mut Ui<'_>, lang: Lang, chat: &Chat) -> Option<ChatMenuAction> {
    let mut action = None;
    if ui
        .menu_item(if chat.pinned {
            t(lang, "unpin_chat")
        } else {
            t(lang, "pin_chat")
        })
        .icon(IconName::Pin)
        .clicked()
    {
        action = Some(ChatMenuAction::TogglePin);
    }
    if ui
        .menu_item(if chat.muted {
            t(lang, "unmute_chat")
        } else {
            t(lang, "mute_chat")
        })
        .icon(if chat.muted {
            IconName::Bell
        } else {
            IconName::BellOff
        })
        .clicked()
    {
        action = Some(ChatMenuAction::ToggleMute);
    }
    ui.menu_separator();
    if ui
        .menu_item(t(lang, "clear_messages"))
        .icon(IconName::Eraser)
        .clicked()
    {
        action = Some(ChatMenuAction::ClearMessages);
    }
    if ui
        .menu_item(t(lang, "delete_chat"))
        .icon(IconName::Trash)
        .danger()
        .clicked()
    {
        action = Some(ChatMenuAction::DeleteConversation);
    }
    action
}

pub(super) fn agent_badge(ui: &mut Ui<'_>, lang: Lang, p: &Palette) {
    ui.container(
        Style::row()
            .h(15.0)
            .px(5.0)
            .items_center()
            .bg(p.agent_soft)
            .border(1.0, p.agent_line)
            .rounded(4.0),
    )
    .children(|ui| {
        ui.text(t(lang, "agent_label"))
            .text_size(8.0)
            .font_weight(FontWeight::BOLD)
            .letter_spacing(0.5)
            .text_color(p.agent_ink);
    });
}

pub(super) fn unread_badge(ui: &mut Ui<'_>, unread: u32, muted: bool, p: &Palette) {
    let label = if unread > 99 {
        "99+".to_string()
    } else {
        unread.to_string()
    };
    let (bg, fg) = if muted {
        (p.surface3, p.muted)
    } else {
        (p.accent, p.on_accent)
    };
    ui.container(
        Style::row()
            .h(19.0)
            .min_w(19.0)
            .px(5.0)
            .items_center()
            .justify_center()
            .bg(bg)
            .rounded(99.0),
    )
    .children(|ui| {
        ui.text(label)
            .text_size(10.0)
            .font_weight(FontWeight::BOLD)
            .text_color(fg);
    });
}

pub(super) fn mention_badge(ui: &mut Ui<'_>, mentions: u32, p: &Palette) {
    ui.container(
        Style::row()
            .h(19.0)
            .px(6.0)
            .items_center()
            .justify_center()
            .bg(p.accent_soft)
            .border(1.0, p.accent)
            .rounded(99.0),
    )
    .children(|ui| {
        ui.text(format!("@{mentions}"))
            .text_size(10.0)
            .font_weight(FontWeight::BOLD)
            .text_color(p.accent_strong);
    });
}

pub(super) fn pending_badge(ui: &mut Ui<'_>, lang: Lang, count: u32, p: &Palette) {
    ui.container(
        Style::row()
            .h(19.0)
            .px(6.0)
            .items_center()
            .bg(p.amber_soft)
            .border(1.0, p.amber_line)
            .rounded(7.0),
    )
    .children(|ui| {
        ui.text(format!(
            "{} {}",
            if lang == Lang::Zh {
                "待确认"
            } else {
                "Review"
            },
            count
        ))
        .text_size(9.5)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.amber_ink);
    });
}

pub(super) fn icon_tip_button(ui: &mut Ui<'_>, icon: IconName, tip: &str, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(32.0, 32.0)
                .items_center()
                .justify_center()
                .rounded(9.0),
        )
        .children_with_response(|ui| {
            ui.icon(icon).size(17.0).text_color(p.muted);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

pub(super) fn mini_icon_button(
    ui: &mut Ui<'_>,
    icon: IconName,
    tip: &str,
    p: &Palette,
    active: bool,
) -> bool {
    let bg = if active { p.accent_soft } else { p.paper };
    let (_, resp) = ui
        .container(
            Style::row()
                .size(24.0, 24.0)
                .items_center()
                .justify_center()
                .rounded(8.0)
                .bg(bg)
                .border(1.0, if active { p.accent } else { p.line }),
        )
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(13.0)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

pub(super) fn mini_header_panel_button(
    ui: &mut Ui<'_>,
    active: bool,
    p: &Palette,
    label: &str,
) -> bool {
    let bg = if active { p.accent_soft } else { p.surface };
    let (_, resp) = ui
        .container(
            Style::row()
                .h(32.0)
                .px(8.0)
                .gap(5.0)
                .items_center()
                .rounded(9.0)
                .bg(bg),
        )
        .children_with_response(|ui| {
            ui.icon(IconName::PanelRight)
                .size(17.0)
                .text_color(if active { p.accent_strong } else { p.muted });
            ui.text(label)
                .text_size(11.5)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

pub(super) fn mini_header_select_button(
    ui: &mut Ui<'_>,
    active: bool,
    p: &Palette,
    tip: &str,
) -> bool {
    let bg = if active { p.accent_soft } else { p.surface };
    let (_, resp) = ui
        .container(
            Style::row()
                .size(32.0, 32.0)
                .items_center()
                .justify_center()
                .rounded(9.0)
                .bg(bg),
        )
        .children_with_response(|ui| {
            ui.icon(IconName::SquareCheck)
                .size(17.0)
                .text_color(if active { p.accent_strong } else { p.muted });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tip);
    resp.clicked()
}

pub(super) fn section_heading(ui: &mut Ui<'_>, label: &str, p: &Palette) {
    ui.text(label.to_uppercase())
        .text_size(10.0)
        .font_weight(FontWeight::BOLD)
        .letter_spacing(0.75)
        .text_color(p.muted);
}

pub(super) fn choice_chip(ui: &mut Ui<'_>, label: &str, active: bool, p: &Palette) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .h(32.0)
                .px(12.0)
                .items_center()
                .bg(if active { p.ink } else { p.paper })
                .border(1.0, if active { p.ink } else { p.line })
                .rounded(9.0),
        )
        .children_with_response(|ui| {
            ui.row().items_center().gap(6.0).children(|ui| {
                if active {
                    ui.icon(IconName::Check).size(13.0).text_color(p.surface);
                }
                ui.text(label)
                    .text_size(12.0)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { p.surface } else { p.ink2 });
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

pub(super) fn form_field(
    ui: &mut Ui<'_>,
    label: &str,
    value: &mut String,
    password: bool,
    p: &Palette,
) {
    ui.column().w_fill().gap(4.0).children(|ui| {
        ui.text(label)
            .text_size(11.0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.ink2);
        if password {
            ui.text_input(value)
                .w_fill()
                .placeholder(label)
                .small()
                .password();
        } else {
            ui.text_input(value).w_fill().placeholder(label).small();
        }
    });
    let _ = p;
}

pub(super) fn landing_text(
    p: &mut Painter<'_>,
    font: Font,
    at: (f32, f32),
    text: &str,
    color: Color,
) {
    p.text(font, (at.0, at.1 - font.size * 0.80), text, color);
}

pub(super) fn paint_landing_canvas(ui: &mut Ui<'_>) {
    ui.canvas(336.0, 198.0).paint(|p| {
        let (w, h) = p.size();
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let s = w / 336.0;
        let y = |v: f32| v * s;
        let ink = Color::hex(0x163d33);
        p.rounded(cpui::Rect::new(0.0, 0.0, w, h), 0.0, Color::hex(0xedf2e9));
        p.rounded(
            cpui::Rect::new(w * 0.72, -h * 0.35, h * 1.1, h * 1.1),
            h * 0.55,
            Color::hex(0xcfe3d5),
        );
        p.rounded(
            cpui::Rect::new(-h * 0.28, h * 0.78, h * 0.62, h * 0.62),
            h * 0.31,
            Color::hex(0xe7dbc4).alpha(0.8),
        );

        // Brand and date pill
        p.rounded(
            cpui::Rect::new(y(16.0), y(13.0), y(12.0), y(12.0)),
            y(4.0),
            Color::hex(0x1c5d4d),
        );
        p.line(
            (y(19.0), y(18.0)),
            (y(25.0), y(18.0)),
            y(1.0),
            Color::hex(0xd9efe6),
        );
        p.line(
            (y(19.0), y(21.0)),
            (y(23.0), y(21.0)),
            y(1.0),
            Color::hex(0xd9efe6),
        );
        landing_text(
            p,
            Font::ui(y(9.0)).weight(FontWeight::BOLD),
            (y(33.0), y(22.0)),
            "morrow",
            ink,
        );
        p.rounded(
            cpui::Rect::new(w - y(58.0), y(11.0), y(44.0), y(15.0)),
            y(8.0),
            Color::hex(0xffffff).alpha(0.75),
        );
        paint_centered_text(
            p,
            Font::ui(y(5.0)).weight(FontWeight::BOLD),
            "JUL 18",
            w - y(36.0),
            y(18.5),
            Color::hex(0x4e5f58),
        );

        // Headline
        let hero = Font::ui(y(22.0)).weight(FontWeight::BOLD);
        landing_text(p, hero, (y(15.0), y(63.0)), "Small teams,", ink);
        landing_text(p, hero, (y(15.0), y(86.0)), "clear work.", ink);
        p.rounded(
            cpui::Rect::new(y(16.0), y(97.0), y(100.0), y(3.0)),
            y(1.5),
            Color::hex(0xa5c0b2),
        );
        p.rounded(
            cpui::Rect::new(y(16.0), y(103.0), y(79.0), y(3.0)),
            y(1.5),
            Color::hex(0xbdd2c6),
        );

        // CTAs
        p.rounded(
            cpui::Rect::new(y(16.0), y(117.0), y(58.0), y(19.0)),
            y(9.5),
            Color::hex(0x1c6a57),
        );
        paint_centered_text(
            p,
            Font::ui(y(6.2)).weight(FontWeight::BOLD),
            "Start free",
            y(45.0),
            y(126.5),
            Color::hex(0xf4fbf8),
        );
        p.rounded(
            cpui::Rect::new(y(80.0), y(117.0), y(56.0), y(19.0)),
            y(9.5),
            Color::hex(0xaec7ba),
        );
        p.rounded(
            cpui::Rect::new(y(81.0), y(118.0), y(54.0), y(17.0)),
            y(8.5),
            Color::hex(0xedf2e9),
        );
        paint_centered_text(
            p,
            Font::ui(y(5.6)).weight(FontWeight::SEMIBOLD),
            "See how it works",
            y(108.0),
            y(126.5),
            Color::hex(0x31594e),
        );

        // Board card
        let bx = w - y(122.0);
        let by = y(36.0);
        let bw = y(104.0);
        let bh = y(130.0);
        p.rounded(
            cpui::Rect::new(bx + y(1.0), by + y(5.0), bw, bh),
            y(10.0),
            Color::hex(0x14352c).alpha(0.12),
        );
        p.rounded(
            cpui::Rect::new(bx, by, bw, bh),
            y(10.0),
            Color::hex(0xffffff),
        );
        p.rounded(
            cpui::Rect::new(bx + y(8.0), by + y(8.0), y(13.0), y(13.0)),
            y(6.5),
            Color::hex(0x1c6a57),
        );
        p.icon(
            IconName::Check,
            cpui::Rect::new(bx + y(10.5), by + y(10.5), y(8.0), y(8.0)),
            Color::hex(0xe9f6f1),
        );
        landing_text(
            p,
            Font::ui(y(6.4)).weight(FontWeight::BOLD),
            (bx + y(26.0), by + y(17.0)),
            "Launch",
            Color::hex(0x213c35),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(42.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0xd9916e),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(34.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0x7da1d0),
        );
        p.rounded(
            cpui::Rect::new(bx + bw - y(26.0), by + y(9.0), y(8.0), y(8.0)),
            y(4.0),
            Color::hex(0xb681ae),
        );

        // Rows
        let rows = [
            (0xedf7f1u32, "DONE", 0xcfe9dcu32, 0x256652u32, true),
            (0xffffff, "REVIEW", 0xf5e7cc, 0x8c611du32, false),
            (0xffffff, "TODO", 0xf0eee9, 0x7e8983, false),
        ];
        for (i, (bg, pill, pill_bg, pill_fg, done)) in rows.iter().enumerate() {
            let ry = by + y(29.0) + i as f32 * y(31.0);
            let rw = bw - y(16.0);
            p.rounded(
                cpui::Rect::new(bx + y(8.0), ry, rw, y(26.0)),
                y(6.0),
                Color::hex(*bg),
            );
            if !*done {
                p.circle(
                    (bx + y(17.0), ry + y(13.0)),
                    y(4.0),
                    y(1.5),
                    Color::hex(0xb9c9c1),
                );
            } else {
                p.rounded(
                    cpui::Rect::new(bx + y(12.0), ry + y(8.0), y(10.0), y(10.0)),
                    y(5.0),
                    Color::hex(0x1d7a63),
                );
                p.icon(
                    IconName::Check,
                    cpui::Rect::new(bx + y(13.5), ry + y(9.5), y(7.0), y(7.0)),
                    Color::hex(0xf1faf6),
                );
            }
            p.rounded(
                cpui::Rect::new(bx + y(26.0), ry + y(9.0), rw * 0.52, y(3.5)),
                y(1.75),
                Color::hex(if *done { 0x4c6c61 } else { 0x6e8179 }),
            );
            p.rounded(
                cpui::Rect::new(bx + y(26.0), ry + y(15.5), rw * 0.34, y(3.0)),
                y(1.5),
                Color::hex(0xa6c3b6),
            );
            p.rounded(
                cpui::Rect::new(bx + rw - y(12.0), ry + y(7.0), y(26.0), y(12.0)),
                y(6.0),
                Color::hex(*pill_bg),
            );
            paint_centered_text(
                p,
                Font::ui(y(4.2)).weight(FontWeight::BOLD),
                pill,
                bx + rw + y(1.0),
                ry + y(13.0),
                Color::hex(*pill_fg),
            );
        }
        let py = by + bh - y(24.0);
        p.rounded(
            cpui::Rect::new(bx + y(8.0), py, bw - y(16.0), y(3.6)),
            y(1.8),
            Color::hex(0xe8ede9),
        );
        p.rounded(
            cpui::Rect::new(bx + y(8.0), py, (bw - y(16.0)) * 0.57, y(3.6)),
            y(1.8),
            Color::hex(0x1d7a63),
        );
        landing_text(
            p,
            Font::ui(y(4.6)).weight(FontWeight::SEMIBOLD),
            (bx + y(8.0), py + y(12.0)),
            "4 of 7 complete",
            Color::hex(0x7e8e87),
        );

        // Floating note
        let fx = bx - y(46.0);
        let fy = by + bh - y(16.0);
        p.rounded(
            cpui::Rect::new(fx + y(1.0), fy + y(4.0), y(68.0), y(28.0)),
            y(8.0),
            Color::hex(0x14352c).alpha(0.14),
        );
        p.rounded(
            cpui::Rect::new(fx, fy, y(68.0), y(28.0)),
            y(8.0),
            Color::hex(0xffffff),
        );
        p.rounded(
            cpui::Rect::new(fx + y(6.0), fy + y(7.0), y(14.0), y(14.0)),
            y(5.0),
            Color::hex(0xefeafb),
        );
        p.icon(
            IconName::Sparkle,
            cpui::Rect::new(fx + y(8.0), fy + y(9.0), y(10.0), y(10.0)),
            Color::hex(0x6958be),
        );
        landing_text(
            p,
            Font::ui(y(4.8)).weight(FontWeight::BOLD),
            (fx + y(24.0), fy + y(12.0)),
            "Review ready",
            Color::hex(0x2c423b),
        );
        landing_text(
            p,
            Font::ui(y(4.0)),
            (fx + y(24.0), fy + y(19.0)),
            "3 insights for launch",
            Color::hex(0x87958e),
        );
    });
}
