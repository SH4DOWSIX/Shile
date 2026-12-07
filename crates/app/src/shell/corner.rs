//! The buttons in the window's bottom-right corner, at the end of the status bar (owner's idea,
//! 2026-12-03, so the title bar keeps its room for tabs): the split-view button (shows the current
//! layout; a click moves on to the next), the one comparing the two folders (while split) and the
//! settings gear. While copies or moves have cards,
//! the operations panel's button comes first ([`crate::operations::cards::summary_button`]).
//!
//! Drawn by whichever side holds the corner ([`crate::pane::role::SideRole::corner`]): the folder
//! view's status bar, or the settings page's. The buttons send actions, so they act on the side in
//! use, exactly like their shortcuts.

use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, prelude::FluentBuilder as _, px,
};
use gpui_component::{h_flex, tooltip::Tooltip};
use shile_core::split::SplitMode;
use shile_ui::metrics::dp;
use shile_ui::{ActiveColors as _, components::IconButton, icons::Icon, metrics};

use crate::strings::{self, compare};
use crate::{keymap, shortcut_list};

/// The split button and the gear, after a thin separator.
pub fn render(mode: SplitMode, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let (icon, label) = match mode {
        SplitMode::One => (Icon::SplitNone, strings::SPLIT_ONE),
        SplitMode::LeftRight => (Icon::SplitLeftRight, strings::SPLIT_LEFT_RIGHT),
        SplitMode::TopBottom => (Icon::SplitTopBottom, strings::SPLIT_TOP_BOTTOM),
    };
    let split = mode != SplitMode::One;
    let split_button = h_flex()
        .id("split-view")
        .flex_none()
        .h(metrics::STATUS_BUTTON_HEIGHT)
        .px(dp(6.))
        .gap(dp(5.))
        .rounded(dp(5.))
        .when(split, |this| this.bg(c.panel))
        .hover(move |s| s.bg(c.hover))
        .tooltip(|window, cx| {
            let split = shortcut_list::hint(&keymap::ToggleSplit, cx);
            let switch = shortcut_list::hint(&keymap::SwitchSide, cx);
            let text = strings::split_tooltip(split.as_deref(), switch.as_deref());
            Tooltip::new(text).build(window, cx)
        })
        .on_click(|_, window, cx| window.dispatch_action(Box::new(keymap::CycleSplit), cx))
        .child(icon.render(dp(13.), c.muted))
        .child(label);
    let compare = IconButton::new(
        "compare-folders",
        Icon::Compare,
        shortcut_list::tip(compare::BUTTON_TIP, &keymap::ToggleCompare, cx),
    )
    .size(metrics::STATUS_BUTTON_HEIGHT)
    .on_click(|_, window, cx| window.dispatch_action(Box::new(keymap::ToggleCompare), cx));
    let gear = IconButton::new(
        "corner-settings",
        Icon::Settings,
        shortcut_list::tip(strings::OPEN_SETTINGS, &keymap::OpenSettings, cx),
    )
    .size(metrics::STATUS_BUTTON_HEIGHT)
    .on_click(|_, window, cx| window.dispatch_action(Box::new(keymap::OpenSettings), cx));
    h_flex()
        .flex_none()
        .gap(dp(4.))
        .children(crate::operations::cards::summary_button(cx))
        .child(div().w(px(1.)).h(dp(14.)).mx(dp(6.)).bg(c.border))
        .when(split, |this| this.child(compare))
        .child(split_button)
        .child(gear)
}
