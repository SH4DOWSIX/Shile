//! Colour tags drawn as dots (DESIGN.md "Colour tags"): one for a tag in a list of tags, or all
//! those on an item, after its name.

use gpui::{App, IntoElement, ParentElement as _, Rems, Styled as _, div};
use gpui_component::h_flex;
use shile_core::tags::{Tag, TagSet};

use crate::{ActiveColors as _, metrics};

/// One tag's dot, `size` across.
pub fn tag_dot(tag: Tag, size: Rems, cx: &App) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .size(size)
        .rounded_full()
        .bg(cx.colors().tag(tag))
}

/// The dots of the tags on an item, in a row (nothing without any).
pub fn tag_dots(tags: TagSet, cx: &App) -> Option<impl IntoElement + use<>> {
    (!tags.is_empty()).then(|| {
        h_flex().flex_none().gap(metrics::TAG_DOT_GAP).children(
            tags.iter()
                .map(|tag| tag_dot(tag, metrics::TAG_DOT_SIZE, cx)),
        )
    })
}
