//! Native CPUI link summary card.

use cpui::{CursorIcon, FontWeight, IconName, Style, Ui};

use super::{LinkPreview, PreviewAction};
use crate::i18n::Lang;
use crate::theme::Palette;

fn tr(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    if lang == Lang::Zh {
        zh
    } else {
        en
    }
}

pub fn render_link_card(
    ui: &mut Ui<'_>,
    preview: &LinkPreview,
    p: &Palette,
    lang: Lang,
    actions: &mut Vec<PreviewAction>,
) {
    let title = preview.title.trim();
    let description = preview.description.trim();
    let domain = if !preview.domain.trim().is_empty() {
        preview.domain.trim()
    } else {
        preview
            .final_url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
    };
    let site_name = if !preview.site_name.trim().is_empty() {
        preview.site_name.trim()
    } else {
        domain
    };
    let has_image = preview
        .image
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let (_, response) = ui
        .container(
            Style::row()
                .w_fill()
                .max_w(460.0)
                .p(10.0)
                .gap(10.0)
                .items_start()
                .bg(p.surface)
                .border(1.0, p.line)
                .rounded(11.0),
        )
        .children_with_response(|ui| {
            ui.container(
                Style::row()
                    .size(38.0, 38.0)
                    .items_center()
                    .justify_center()
                    .bg(p.accent_soft)
                    .border(1.0, p.line)
                    .rounded(9.0),
            )
            .children(|ui| {
                ui.icon(if has_image {
                    IconName::Image
                } else {
                    IconName::Link
                })
                .size(18.0)
                .text_color(p.accent_strong);
            });
            ui.column().w_fill().gap(2.0).children(|ui| {
                ui.row().w_fill().items_center().gap(6.0).children(|ui| {
                    ui.text(site_name)
                        .text_size(10.0)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .truncate();
                    if !domain.is_empty() && domain != site_name {
                        ui.text(format!("· {domain}"))
                            .text_size(10.0)
                            .text_color(p.faint)
                            .truncate();
                    }
                });
                if title.is_empty() {
                    ui.text(preview.url.as_str())
                        .text_size(12.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .w_fill()
                        .truncate();
                } else {
                    ui.text(title)
                        .text_size(12.5)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .w_fill()
                        .truncate();
                }
                if !description.is_empty() {
                    ui.text(description)
                        .text_size(11.0)
                        .text_color(p.ink2)
                        .w_fill()
                        .truncate();
                }
            });
            ui.icon(IconName::ArrowUpRight)
                .size(14.0)
                .text_color(p.muted);
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if response.clicked() {
        let url = if preview.final_url.trim().is_empty() {
            preview.url.clone()
        } else {
            preview.final_url.clone()
        };
        actions.push(PreviewAction::OpenUrl(url));
    }
    let _ = tr(lang, "", "");
}
