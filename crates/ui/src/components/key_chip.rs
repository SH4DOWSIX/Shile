//! A keyboard shortcut drawn as a small chip ("Ctrl+Shift+T"): the list of shortcuts on the
//! settings page uses it, one chip per key that runs a command. There most are buttons
//! ([`key_button`]): a click changes the key.

use crate::metrics::dp;
use gpui::{
    App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
};

use super::text_tooltip;
use crate::{ActiveColors as _, fonts, metrics};

/// One shortcut, written as Windows does, in a chip: `panel` background, 1 px `border`, 4 px
/// radius, mono 11 px in `text`.
pub fn key_chip(keys: SharedString, cx: &App) -> impl IntoElement + use<> {
    chip(keys, cx)
}

/// A chip to click, named `tooltip`. While `waiting` for its new keys it's outlined and written in
/// the accent colour.
pub fn key_button(
    id: impl Into<ElementId>,
    keys: SharedString,
    waiting: bool,
    tooltip: SharedString,
    cx: &App,
) -> Stateful<Div> {
    let c = *cx.colors();
    chip(keys, cx)
        .id(id)
        .cursor_pointer()
        .when(waiting, |this| {
            this.border_color(c.accent).text_color(c.accent)
        })
        .when(!waiting, |this| {
            this.hover(move |s| s.bg(c.raised).border_color(c.accent))
                .tooltip(text_tooltip(tooltip))
        })
}

fn chip(keys: SharedString, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .flex_shrink_0()
        .px(dp(6.))
        .py(dp(2.))
        .rounded(dp(4.))
        .border_1()
        .border_color(c.border)
        .bg(c.panel)
        .font_family(fonts::MONO_FAMILY)
        .text_size(metrics::TEXT_MONO_SMALL)
        .text_color(c.text)
        .whitespace_nowrap()
        .child(keys)
}
