use super::*;
use crate::preview::image::ImageViewerModel;
use crate::preview::link;
use crate::preview::PreviewAction;

impl DesktopApp {
    pub(super) fn schedule_link_previews(&mut self) {
        let DesktopApp {
            state, ui, service, ..
        } = self;
        let Some(account) = state.accounts.get(state.active_account) else {
            return;
        };
        if account.real.is_none() {
            return;
        }
        let account_id = account.id.clone();
        let revision = account.view_revision;
        let Some(chat) = state.active_chat() else {
            return;
        };
        let key = link_scan_key(&account_id, chat, revision);
        let stale = ui.link_scan.as_ref().is_none_or(|scan| scan.key != key);
        if stale {
            // Bound work to the recent window of the active conversation and
            // cache URL extraction until the message list changes.
            let urls: Vec<String> = chat
                .messages
                .iter()
                .rev()
                .take(120)
                .filter_map(|message| {
                    link::card_url_for_message_cached(&mut ui.preview.text_links, message)
                })
                .collect();
            ui.link_scan = Some(LinkScanCache { key, urls });
        }
        let Some(scan) = ui.link_scan.as_ref() else {
            return;
        };
        let mut started = 0usize;
        for url in &scan.urls {
            if started >= 6 {
                break;
            }
            if ui.preview.link.preview(url).is_some() {
                continue;
            }
            if ui.preview.link.mark_loading(url) {
                started += 1;
                if let Some(service) = service {
                    service.fetch_link_preview(&account_id, url);
                } else {
                    ui.preview
                        .link
                        .finish(url, Err("server unavailable".into()));
                }
            }
        }
    }

    pub(super) fn image_message_ids(&self) -> Vec<String> {
        self.state
            .active_chat()
            .map(|chat| {
                chat.messages
                    .iter()
                    .filter(|message| matches!(message.kind, MessageKind::Image(_)))
                    .map(|message| message.id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn image_viewer_overlay(&mut self, ui: &mut Ui<'_>, p: &Palette) {
        let lang = self.state.lang;
        let Some(active_id) = self.ui.preview.image.active_id().map(str::to_string) else {
            return;
        };
        let ids = self.image_message_ids();
        let total = ids.len().max(1);
        let index = ids.iter().position(|id| id == &active_id).unwrap_or(0);
        let message = self
            .state
            .active_chat()
            .and_then(|chat| chat.message(&active_id))
            .cloned();
        let bitmap = self.ui.loaded_images.get(&active_id).cloned();
        let mut caption = String::new();
        let mut source = String::new();
        let mut error: Option<String> = None;
        let mut loading = false;
        if let Some(message) = &message {
            if let MessageKind::Image(card) = &message.kind {
                caption = card.caption.get(lang).to_string();
                match &card.source {
                    ImageSource::File(path) => {
                        source = path.display().to_string();
                        loading = bitmap.is_none();
                    }
                    ImageSource::Remote(url) => {
                        source = url.clone();
                        loading = bitmap.is_none();
                    }
                    ImageSource::DemoLanding => {
                        source = "demo".into();
                        if bitmap.is_none() {
                            error = Some(t(lang, "image_failed").to_string());
                        }
                    }
                    ImageSource::Unavailable => {
                        error = Some(t(lang, "image_failed").to_string());
                    }
                }
            }
        } else {
            error = Some(t(lang, "image_failed").to_string());
        }
        let model = ImageViewerModel {
            bitmap: bitmap.as_ref(),
            caption: &caption,
            source: &source,
            index,
            total,
            loading,
            error: error.as_deref(),
        };
        let actions =
            crate::preview::image::render_overlay(ui, &mut self.ui.preview.image, &model, p, lang);
        for action in actions {
            self.apply_preview_action(ui, p, action);
        }
    }

    pub(super) fn apply_preview_action(
        &mut self,
        ui: &mut Ui<'_>,
        _p: &Palette,
        action: PreviewAction,
    ) {
        let lang = self.state.lang;
        match action {
            PreviewAction::OpenUrl(url) => open_url_external(ui, &url),
            PreviewAction::CopyText(text) => {
                ui.copy_text(text);
                ui.toast(t(lang, "copied"));
            }
            PreviewAction::OpenImage(message_id) => {
                self.ui.preview.image.open(message_id);
                self.request_missing_media();
            }
            PreviewAction::ImageClose => {
                self.ui.preview.image.close();
            }
            PreviewAction::ImageNext | PreviewAction::ImagePrev => {
                let ids = self.image_message_ids();
                if ids.is_empty() {
                    return;
                }
                let current = self.ui.preview.image.active_id().map(str::to_string);
                let current_index = current
                    .as_deref()
                    .and_then(|id| ids.iter().position(|item| item == id))
                    .unwrap_or(0);
                let next_index = if matches!(action, PreviewAction::ImageNext) {
                    (current_index + 1) % ids.len()
                } else {
                    (current_index + ids.len() - 1) % ids.len()
                };
                self.ui.preview.image.open(ids[next_index].clone());
                self.request_missing_media();
            }
            PreviewAction::ImageZoomIn => self.ui.preview.image.zoom_by(1.25),
            PreviewAction::ImageZoomOut => self.ui.preview.image.zoom_by(0.8),
            PreviewAction::ImageReset => self.ui.preview.image.reset_view(),
            PreviewAction::ImageCopy => {
                let Some(id) = self.ui.preview.image.active_id().map(str::to_string) else {
                    return;
                };
                let Some(bitmap) = self.ui.loaded_images.get(&id).cloned() else {
                    ui.toast(t(lang, "image_failed"));
                    return;
                };
                if let Some(image) = ClipboardImage::from_bitmap(&bitmap) {
                    ui.copy_image(image);
                    ui.toast(t(lang, "copied"));
                } else {
                    ui.toast(t(lang, "image_failed"));
                }
            }
            PreviewAction::ImageSave => {
                let Some(id) = self.ui.preview.image.active_id().map(str::to_string) else {
                    return;
                };
                let source = self
                    .state
                    .active_chat()
                    .and_then(|chat| chat.message(&id))
                    .and_then(|message| match &message.kind {
                        MessageKind::Image(card) => Some(card.source.clone()),
                        _ => None,
                    });
                if let Some(ImageSource::File(path)) = source {
                    if path.exists() {
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| "image.png".into());
                        match self.save_downloaded_file(&path, &name) {
                            Ok(saved) => {
                                ui.toast(format!("{} {}", t(lang, "file_saved"), saved.display()));
                            }
                            Err(error) => {
                                ui.toast(format!("{}: {error}", t(lang, "file_saved")));
                            }
                        }
                    } else {
                        ui.toast(t(lang, "image_failed"));
                    }
                } else {
                    ui.toast(t(lang, "image_loading"));
                }
            }
            PreviewAction::ImageOpenOriginal => {
                let Some(id) = self.ui.preview.image.active_id().map(str::to_string) else {
                    return;
                };
                let source = self
                    .state
                    .active_chat()
                    .and_then(|chat| chat.message(&id))
                    .and_then(|message| match &message.kind {
                        MessageKind::Image(card) => Some(card.source.clone()),
                        _ => None,
                    });
                match source {
                    Some(ImageSource::File(path)) if path.exists() => {
                        open_path_external(ui, &path);
                    }
                    Some(ImageSource::Remote(url)) => open_url_external(ui, &url),
                    _ => {
                        ui.toast(t(lang, "image_failed"));
                    }
                }
            }
        }
    }
}
