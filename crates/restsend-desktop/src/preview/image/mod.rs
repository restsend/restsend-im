//! Native CPUI image lightbox state and overlay.

use cpui::{Bitmap, Color, CursorIcon, IconName, Key, Place, Style, Ui};

use super::PreviewAction;
use crate::i18n::Lang;
use crate::theme::Palette;

const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 8.0;

#[derive(Clone, Debug)]
pub struct ImageViewer {
    pub message_id: String,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub dragging: bool,
    pub last_pointer: Option<(f32, f32)>,
}

impl ImageViewer {
    pub fn new(message_id: impl Into<String>) -> Self {
        Self {
            message_id: message_id.into(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            dragging: false,
            last_pointer: None,
        }
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.dragging = false;
        self.last_pointer = None;
    }
}

#[derive(Default)]
pub struct ImageViewerState {
    current: Option<ImageViewer>,
}

impl ImageViewerState {
    pub fn open(&mut self, message_id: impl Into<String>) {
        let id = message_id.into();
        if self
            .current
            .as_ref()
            .is_some_and(|viewer| viewer.message_id == id)
        {
            return;
        }
        self.current = Some(ImageViewer::new(id));
    }

    pub fn close(&mut self) {
        self.current = None;
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    pub fn active_id(&self) -> Option<&str> {
        self.current
            .as_ref()
            .map(|viewer| viewer.message_id.as_str())
    }

    #[cfg(test)]
    pub fn current(&self) -> Option<&ImageViewer> {
        self.current.as_ref()
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let Some(viewer) = &mut self.current else {
            return;
        };
        if factor.is_finite() && factor > 0.0 && viewer.zoom.is_finite() {
            viewer.zoom = (viewer.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn reset_view(&mut self) {
        if let Some(viewer) = &mut self.current {
            viewer.reset_view();
        }
    }
}

pub struct ImageViewerModel<'a> {
    pub bitmap: Option<&'a Bitmap>,
    pub caption: &'a str,
    pub source: &'a str,
    pub index: usize,
    pub total: usize,
    pub loading: bool,
    pub error: Option<&'a str>,
}

fn tr(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    if lang == Lang::Zh {
        zh
    } else {
        en
    }
}

pub fn render_overlay(
    ui: &mut Ui<'_>,
    state: &mut ImageViewerState,
    model: &ImageViewerModel<'_>,
    _p: &Palette,
    lang: Lang,
) -> Vec<PreviewAction> {
    let Some(viewer) = state.current.as_mut() else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    if ui.key_pressed(Key::Escape) {
        actions.push(PreviewAction::ImageClose);
    }
    if model.total > 1 {
        if ui.key_pressed(Key::Left) {
            actions.push(PreviewAction::ImagePrev);
        }
        if ui.key_pressed(Key::Right) {
            actions.push(PreviewAction::ImageNext);
        }
    }
    let (window_w, window_h) = ui.window_size();
    let window_w = if window_w.is_finite() {
        window_w.clamp(320.0, 16_000.0)
    } else {
        320.0
    };
    let window_h = if window_h.is_finite() {
        window_h.clamp(240.0, 16_000.0)
    } else {
        240.0
    };
    let stage_h = (window_h - 52.0).max(160.0);
    if !viewer.zoom.is_finite() {
        viewer.zoom = 1.0;
    }
    viewer.zoom = viewer.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    if !viewer.pan.0.is_finite() || !viewer.pan.1.is_finite() {
        viewer.pan = (0.0, 0.0);
    }
    viewer.pan.0 = viewer.pan.0.clamp(-8000.0, 8000.0);
    viewer.pan.1 = viewer.pan.1.clamp(-8000.0, 8000.0);
    let scrim = Color::hex(0x000000).alpha(0.84);
    ui.overlay(Place::Fill).fill().bg(scrim).children(|ui| {
        ui.column().w(window_w).h(window_h).gap(0.0).children(|ui| {
            // Top toolbar
            ui.row()
                .w_fill()
                .h(52.0)
                .px(18.0)
                .items_center()
                .justify_between()
                .gap(12.0)
                .children(|ui| {
                    ui.row().items_center().gap(10.0).children(|ui| {
                        ui.icon(IconName::Image)
                            .size(16.0)
                            .text_color(Color::hex(0xf4f7f5));
                        if !model.caption.trim().is_empty() {
                            ui.text(model.caption)
                                .text_size(12.5)
                                .font_weight(cpui::FontWeight::SEMIBOLD)
                                .text_color(Color::hex(0xf4f7f5))
                                .truncate();
                        }
                        if model.total > 1 {
                            ui.text(format!("{} / {}", model.index + 1, model.total))
                                .text_size(11.0)
                                .text_color(Color::hex(0xa9b7b1))
                                .tabular_nums(true);
                        }
                    });
                    ui.row().items_center().gap(6.0).children(|ui| {
                        if model.total > 1 {
                            if ui.button("<").small().clicked() {
                                actions.push(PreviewAction::ImagePrev);
                            }
                            if ui.button(">").small().clicked() {
                                actions.push(PreviewAction::ImageNext);
                            }
                        }
                        if ui.button("-").small().clicked() {
                            actions.push(PreviewAction::ImageZoomOut);
                        }
                        ui.text(format!("{:.0}%", viewer.zoom * 100.0))
                            .text_size(11.0)
                            .text_color(Color::hex(0xdbe5e1))
                            .tabular_nums(true);
                        if ui.button("+").small().clicked() {
                            actions.push(PreviewAction::ImageZoomIn);
                        }
                        if ui
                            .button(tr(lang, "重置", "Reset"))
                            .small()
                            .outline()
                            .clicked()
                        {
                            actions.push(PreviewAction::ImageReset);
                        }
                        if ui
                            .button(tr(lang, "复制", "Copy"))
                            .small()
                            .outline()
                            .clicked()
                        {
                            actions.push(PreviewAction::ImageCopy);
                        }
                        if ui
                            .button(tr(lang, "另存为", "Save as"))
                            .small()
                            .outline()
                            .clicked()
                        {
                            actions.push(PreviewAction::ImageSave);
                        }
                        if !model.source.is_empty()
                            && ui
                                .button(tr(lang, "原图", "Original"))
                                .small()
                                .outline()
                                .clicked()
                        {
                            actions.push(PreviewAction::ImageOpenOriginal);
                        }
                        if ui
                            .button(tr(lang, "关闭", "Close"))
                            .small()
                            .outline()
                            .clicked()
                        {
                            actions.push(PreviewAction::ImageClose);
                        }
                    });
                });
            ui.container(
                Style::row()
                    .w_fill()
                    .h(1.0)
                    .bg(Color::hex(0xffffff).alpha(0.10)),
            );

            // Stage
            let (_, stage) = ui
                .stack()
                .w_fill()
                .h(stage_h)
                .overflow_hidden()
                .children_with_response(|ui| {
                    if let Some(bitmap) = model.bitmap {
                        let (w, h) = bitmap.size();
                        let w = w.max(1) as f32;
                        let h = h.max(1) as f32;
                        let fit = (900.0 / w).min(620.0 / h).min(3.0);
                        let dw = (w * fit * viewer.zoom).clamp(32.0, 5000.0);
                        let dh = (h * fit * viewer.zoom).clamp(32.0, 5000.0);
                        ui.stack()
                            .w_fill()
                            .h(stage_h)
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .children(|ui| {
                                ui.container(
                                    Style::column()
                                        .w(dw)
                                        .h(dh)
                                        .rounded(8.0)
                                        .overflow_hidden()
                                        .bg(Color::hex(0x111614)),
                                )
                                .translate(viewer.pan.0, viewer.pan.1)
                                .children(|ui| {
                                    ui.image(bitmap).size(dw, dh).alt(model.caption);
                                });
                            });
                    } else if let Some(error) = model.error {
                        ui.column()
                            .w_fill()
                            .h(stage_h)
                            .items_center()
                            .justify_center()
                            .gap(8.0)
                            .children(|ui| {
                                ui.icon(IconName::Alert)
                                    .size(26.0)
                                    .text_color(Color::hex(0xe58b78));
                                ui.text(error)
                                    .text_size(12.5)
                                    .text_color(Color::hex(0xdbe5e1));
                            });
                    } else {
                        ui.column()
                            .w_fill()
                            .h(stage_h)
                            .items_center()
                            .justify_center()
                            .gap(8.0)
                            .children(|ui| {
                                ui.icon(IconName::Image)
                                    .size(28.0)
                                    .text_color(Color::hex(0x93a29b));
                                ui.text(if model.loading {
                                    tr(lang, "正在加载图片…", "Loading image…")
                                } else {
                                    tr(lang, "图片不可用", "Image unavailable")
                                })
                                .text_size(12.5)
                                .text_color(Color::hex(0xa9b7b1));
                            });
                    }
                });
            if let Some(pointer) = ui.pointer() {
                if stage.hovered() {
                    if ui.input().pressed {
                        viewer.dragging = true;
                        viewer.last_pointer = Some(pointer);
                    }
                    if viewer.dragging && !ui.input().down {
                        viewer.dragging = false;
                        viewer.last_pointer = None;
                    }
                    if viewer.dragging {
                        if let Some(last) = viewer.last_pointer {
                            let dx = (pointer.0 - last.0).clamp(-256.0, 256.0);
                            let dy = (pointer.1 - last.1).clamp(-256.0, 256.0);
                            if dx.is_finite() && dy.is_finite() {
                                viewer.pan.0 = (viewer.pan.0 + dx).clamp(-8000.0, 8000.0);
                                viewer.pan.1 = (viewer.pan.1 + dy).clamp(-8000.0, 8000.0);
                            }
                        }
                        viewer.last_pointer = Some(pointer);
                        ui.set_cursor(CursorIcon::Grabbing);
                    } else {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    let scroll = ui.input().scroll;
                    if scroll.is_finite() && scroll.abs() > 0.01 && !viewer.dragging {
                        let factor = (-scroll.clamp(-500.0, 500.0) * 0.0015).exp();
                        if factor.is_finite() && factor > 0.0 {
                            viewer.zoom = (viewer.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
                        }
                    }
                } else if viewer.dragging && !ui.input().down {
                    viewer.dragging = false;
                    viewer.last_pointer = None;
                }
            }
            // Double click on the stage resets view.
            if stage.clicked() && stage.clicks() >= 2 {
                viewer.reset_view();
            }
            if viewer.zoom != 1.0 || viewer.pan != (0.0, 0.0) {
                ui.row().w_fill().justify_center().py(8.0).children(|ui| {
                    ui.text(tr(
                        lang,
                        "滚轮缩放 · 拖动平移 · 双击重置 · Esc 关闭",
                        "Wheel to zoom · drag to pan · double-click to reset · Esc to close",
                    ))
                    .text_size(10.5)
                    .text_color(Color::hex(0x93a29b));
                });
            }
        });
    });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_close_and_reset_state() {
        let mut state = ImageViewerState::default();
        assert!(!state.is_open());
        state.open("m1");
        assert_eq!(state.active_id(), Some("m1"));
        state.zoom_by(2.0);
        assert_eq!(state.current().unwrap().zoom, 2.0);
        state.reset_view();
        assert_eq!(state.current().unwrap().zoom, 1.0);
        state.close();
        assert!(state.active_id().is_none());
    }

    #[test]
    fn open_same_message_keeps_zoom() {
        let mut state = ImageViewerState::default();
        state.open("m1");
        state.zoom_by(1.5);
        state.open("m1");
        assert_eq!(state.current().unwrap().zoom, 1.5);
        state.open("m2");
        assert_eq!(state.active_id(), Some("m2"));
        assert_eq!(state.current().unwrap().zoom, 1.0);
    }

    #[test]
    fn invalid_zoom_factors_are_ignored() {
        let mut state = ImageViewerState::default();
        state.open("m1");
        state.zoom_by(f32::NAN);
        state.zoom_by(-1.0);
        assert_eq!(state.current().unwrap().zoom, 1.0);
    }

    #[test]
    fn zoom_is_clamped() {
        let mut state = ImageViewerState::default();
        state.open("m1");
        for _ in 0..100 {
            state.zoom_by(2.0);
        }
        assert_eq!(state.current().unwrap().zoom, MAX_ZOOM);
        for _ in 0..100 {
            state.zoom_by(0.5);
        }
        assert_eq!(state.current().unwrap().zoom, MIN_ZOOM);
    }
}
