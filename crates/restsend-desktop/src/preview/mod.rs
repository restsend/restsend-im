//! Rich message preview features: Markdown, image lightbox and link cards.
//!
//! The submodules own their state and rendering. `DesktopApp` only maps the
//! returned [`PreviewAction`] values onto app-level actions.

pub mod image;
pub mod link;
pub mod markdown;

/// Actions emitted by preview renderers for the app host to execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewAction {
    OpenUrl(String),
    CopyText(String),
    OpenImage(String),
    ImageClose,
    ImagePrev,
    ImageNext,
    ImageZoomIn,
    ImageZoomOut,
    ImageReset,
    ImageCopy,
    ImageSave,
    ImageOpenOriginal,
}

#[derive(Default)]
pub struct PreviewState {
    pub markdown: markdown::MarkdownCache,
    pub image: image::ImageViewerState,
    pub link: link::LinkState,
    pub text_links: link::TextLinkCache,
}
