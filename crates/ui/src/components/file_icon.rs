//! The small icons in front of names in the file list and elsewhere (DESIGN.md, "File list"):
//!
//! - Folder: the folder outline in the accent colour over a 20 % accent fill.
//! - File: a 16 px outlined badge holding the extension in tiny mono capitals.
//! - Link: the item's own icon with a small link mark.
//!
//! - Image: Windows' own icon for the file, once it has been fetched (the badge shows until then).

use crate::metrics::dp;
use std::sync::Arc;

use gpui::{
    App, IntoElement, ParentElement as _, RenderImage, RenderOnce, SharedString, Styled as _,
    Window, div, img, prelude::FluentBuilder as _,
};

use crate::{ActiveColors as _, fonts, icons::Icon, metrics};

/// What kind of icon to draw.
#[derive(Clone)]
pub enum FileIconKind {
    /// A folder (or a link to one).
    Folder,
    /// A file, with its extension (may be empty).
    File(SharedString),
    /// Windows' own icon for the file.
    Image(Arc<RenderImage>),
}

/// A 16 px file or folder icon.
#[derive(IntoElement)]
pub struct FileIcon {
    kind: FileIconKind,
    link: bool,
}

impl FileIcon {
    /// A folder icon.
    pub fn folder() -> Self {
        Self {
            kind: FileIconKind::Folder,
            link: false,
        }
    }

    /// A file icon showing `extension` (shortened to four characters).
    pub fn file(extension: &str) -> Self {
        let short: String = extension.chars().take(4).collect::<String>().to_uppercase();
        Self {
            kind: FileIconKind::File(short.into()),
            link: false,
        }
    }

    /// Windows' own icon for the file.
    pub fn image(image: Arc<RenderImage>) -> Self {
        Self {
            kind: FileIconKind::Image(image),
            link: false,
        }
    }

    /// Adds the small link mark (for junctions and symbolic links).
    pub fn link(mut self, link: bool) -> Self {
        self.link = link;
        self
    }
}

impl RenderOnce for FileIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let size = metrics::ICON_SIZE;
        let base = match self.kind {
            FileIconKind::Folder => div()
                .relative()
                .size(size)
                .child(
                    Icon::FolderFill
                        .render(size, c.accent_fill)
                        .absolute()
                        .top_0()
                        .left_0(),
                )
                .child(
                    Icon::Folder
                        .render(size, c.accent)
                        .absolute()
                        .top_0()
                        .left_0(),
                ),
            FileIconKind::Image(image) => div().size(size).child(img(image).size(size)),
            FileIconKind::File(extension) => div()
                .flex()
                .items_center()
                .justify_center()
                .h(size)
                .min_w(size)
                .px(dp(1.))
                .rounded(dp(3.))
                .border_1()
                .border_color(c.chip)
                .font_family(fonts::MONO_FAMILY)
                .text_size(dp(7.))
                .line_height(dp(8.))
                .text_color(c.muted)
                .child(extension),
        };
        div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_w(size)
            .h(size)
            .child(base)
            .when(self.link, |this| {
                this.child(
                    div()
                        .absolute()
                        .bottom(dp(-3.))
                        .left(dp(-3.))
                        .rounded(dp(2.))
                        .bg(c.bg)
                        .child(Icon::Link.render(dp(9.), c.muted)),
                )
            })
    }
}
