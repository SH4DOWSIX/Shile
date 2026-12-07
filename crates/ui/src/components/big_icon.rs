//! A big file or folder picture, any size: the preview pane's (56 px) and the icons view's cards
//! (Phase 4 task 2). The small icons in rows are [`super::FileIcon`].
//!
//! - Folder: the folder outline in the accent colour over a 20 % accent fill.
//! - File: the file outline in `muted` with the extension in a small outlined label near its
//!   bottom (the icons view shows Windows' own big icon instead once it's fetched).
//! - Image: a picture fitted inside the square (Windows' big icon for the file).
//! - Link: any of these with a small link mark at the bottom left.

use std::sync::Arc;

use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, Pixels, Rems, RenderImage, RenderOnce,
    Styled as _, Window, div, img, prelude::FluentBuilder as _, px,
};

use crate::metrics::dp;
use crate::{ActiveColors as _, fonts, icons::Icon};

/// What the picture shows.
#[derive(Clone)]
pub enum BigIconKind {
    Folder,
    /// A file, with its extension (may be empty).
    File(String),
    /// A picture of the file (Windows' big icon), fitted inside the square.
    Image(Arc<RenderImage>),
}

/// A big file or folder picture, `size` square.
#[derive(IntoElement)]
pub struct BigIcon {
    kind: BigIconKind,
    size: Rems,
    link: bool,
}

impl BigIcon {
    pub fn new(kind: BigIconKind, size: Rems) -> Self {
        Self {
            kind,
            size,
            link: false,
        }
    }

    /// Adds the small link mark (for junctions and symbolic links).
    pub fn link(mut self, link: bool) -> Self {
        self.link = link;
        self
    }
}

impl RenderOnce for BigIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let size = self.size;
        // How big this is next to the preview pane's 56 px, which the label's sizes are made for.
        let side: Pixels = size.to_pixels(window.rem_size());
        let ratio = (f32::from(side) / f32::from(dp(56.).to_pixels(window.rem_size()))).max(0.4);
        let base: AnyElement = match self.kind {
            BigIconKind::Folder => div()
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
                )
                .into_any_element(),
            BigIconKind::Image(image) => div()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .child(img(image).max_w(size).max_h(size))
                .into_any_element(),
            BigIconKind::File(extension) => div()
                .relative()
                .size(size)
                .child(Icon::File.render(size, c.muted))
                .when(!extension.is_empty(), |this| {
                    this.child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(dp(9. * ratio))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .px(dp(4. * ratio))
                                    .rounded(dp(3.))
                                    .border_1()
                                    .border_color(c.chip)
                                    .bg(c.panel)
                                    .font_family(fonts::MONO_FAMILY)
                                    .text_size(dp((10. * ratio).max(7.)))
                                    .line_height(dp((14. * ratio).max(9.)))
                                    .text_color(c.muted)
                                    .max_w(dp(52. * ratio))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(extension.chars().take(5).collect::<String>()),
                            ),
                    )
                })
                .into_any_element(),
        };
        let mark = (18. * ratio).clamp(10., 22.);
        div()
            .relative()
            .flex_none()
            .child(base)
            .when(self.link, |this| {
                this.child(
                    div()
                        .absolute()
                        .bottom(dp(-2.))
                        .left(dp(-4.))
                        .p(px(2.))
                        .rounded(dp(4.))
                        .bg(c.panel)
                        .child(Icon::Link.render(dp(mark), c.muted)),
                )
            })
    }
}
