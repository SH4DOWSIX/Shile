//! The sidebar's TAGS section (Phase 6 task 3, mockup L1): each colour tag with its dot, its name
//! and how many items have it. A click shows those items, from every folder
//! ([`crate::explorer`]'s `tagged`); a middle-click does so in a new tab.

use gpui::{
    AnyElement, App, IntoElement as _, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, prelude::FluentBuilder as _,
};
use shile_core::Place;
use shile_core::sidebar_layout::Section;
use shile_core::tags::Tag;
use shile_ui::components::{tag_dot, text_tooltip};
use shile_ui::{Colors, fonts, metrics};

use super::{OnNavigate, goes_to, headings, item, label};
use crate::{strings, tags};

/// The TAGS heading and (unless it's collapsed) its rows. `current` is the tag being shown, if one is.
pub fn render(
    current: Option<Tag>,
    on_navigate: &OnNavigate,
    c: &Colors,
    cx: &App,
) -> Vec<AnyElement> {
    let heading = headings::with_menu(Section::Tags, c, cx).into_any_element();
    if headings::is_collapsed(Section::Tags, cx) {
        return vec![heading];
    }
    let all = tags::current(cx);
    let rows = Tag::ALL.map(|tag| {
        let count = all.count(tag);
        let row = item(("tag", tag as usize), current == Some(tag), c)
            .h(metrics::SIDEBAR_ITEM_HEIGHT)
            .child(
                // As wide as the other rows' icons, so the names line up.
                div()
                    .flex_none()
                    .w(metrics::ICON_SIZE)
                    .flex()
                    .justify_center()
                    .child(tag_dot(tag, metrics::TAG_LIST_DOT_SIZE, cx)),
            )
            .child(label(strings::tags::name(tag), c).flex_1())
            .when(count > 0, |row| {
                row.child(
                    div()
                        .flex_none()
                        .relative()
                        .top(metrics::TEXT_BESIDE_ICON_NUDGE)
                        .font_family(fonts::MONO_FAMILY)
                        .text_size(metrics::TEXT_MONO_SMALL)
                        .text_color(c.muted)
                        .child(shile_core::format::count(count)),
                )
            })
            .tooltip(text_tooltip(strings::tags::sidebar_tooltip(
                strings::tags::name(tag),
            )));
        goes_to(row, Place::Tagged(tag), on_navigate).into_any_element()
    });
    std::iter::once(heading).chain(rows).collect()
}
