//! Tooltips that keep out of the way of right-click menus.
//!
//! GPUI waits a moment before showing a tooltip, and a right-click doesn't cancel that wait, so
//! a tooltip could pop up on top of the menu the right-click just opened. Menus call
//! [`note_menu_opened`] as they open; tooltips made with [`text_tooltip`] stay empty for a moment
//! after that. Moving onto the item again later shows the tooltip as usual. [`no_tooltip`] keeps a
//! parent's tooltip off a part where it doesn't apply.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, AppContext as _, Context, Empty, IntoElement, Render, SharedString, Window,
};
use gpui_component::tooltip::Tooltip;

/// How long after a menu opens tooltips stay quiet: longer than GPUI's wait before showing one.
const QUIET_FOR: Duration = Duration::from_millis(1500);

thread_local! {
    // Menus and tooltips both live on the UI thread.
    static MENU_OPENED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Call when a right-click menu opens (in its builder).
pub fn note_menu_opened() {
    MENU_OPENED.with(|opened| opened.set(Some(Instant::now())));
}

/// A tooltip builder showing `text`, unless a menu has just opened.
pub fn text_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |window, cx| {
        let menu_just_opened = MENU_OPENED
            .with(Cell::get)
            .is_some_and(|opened| opened.elapsed() < QUIET_FOR);
        if menu_just_opened {
            cx.new(|_| NoTooltip).into()
        } else {
            Tooltip::new(text.clone()).build(window, cx)
        }
    }
}

/// A tooltip that shows nothing: put it on a part of an element whose own tooltip doesn't apply
/// there (the path field's "Click to type a path" over its folder names, which navigate instead).
pub fn no_tooltip() -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    |_, cx| cx.new(|_| NoTooltip).into()
}

/// Draws nothing: the tooltip that was waiting when a menu opened, or [`no_tooltip`].
struct NoTooltip;

impl Render for NoTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
