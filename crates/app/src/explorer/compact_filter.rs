//! The filter box, folded small while the window is split side by side ([`super::toolbar::folds`];
//! owner, 2026-12-05), so the path field keeps its room. It shows as a 30 px search button; a click (or Ctrl+F / Ctrl+E)
//! opens the whole box over the toolbar to its left, to type in. When the keyboard leaves it
//! (Enter, Escape, a click elsewhere) it folds again; while it still filters, a small accent dot
//! on the button says so, and its tooltip names the text.
//!
//! The box itself is the same [`super::filter_box::FilterBox`] as everywhere: it is always drawn,
//! only clipped to the button's size while folded, so Ctrl+F can always give it the keyboard.

use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _,
};
use shile_ui::ActiveColors as _;
use shile_ui::components::text_tooltip;
use shile_ui::metrics::{self, dp};

use super::{ExplorerView, search_panel};
use crate::{keymap, shortcut_list, strings};

/// The folded filter box for `view`: a button-sized slot whose box opens leftwards over the
/// toolbar while it has the keyboard.
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let filter_box = view.filter_box().clone();
    let (open, text) = {
        let f = filter_box.read(cx);
        (f.is_focused(), f.text(cx))
    };
    let filtering = !text.is_empty();
    let key = shortcut_list::hint(&keymap::FocusFilter, cx);
    let width = if open {
        metrics::SEARCH_WIDTH
    } else {
        metrics::NAV_BUTTON_SIZE
    };
    let opener = filter_box.downgrade();
    div()
        .relative()
        .flex_none()
        .size(metrics::NAV_BUTTON_SIZE)
        .ml(dp(6.))
        .child(
            div()
                .id("compact-filter")
                .absolute()
                .top_0()
                .right_0()
                .h(metrics::NAV_BUTTON_SIZE)
                .w(width)
                .rounded(metrics::FIELD_RADIUS)
                .overflow_hidden()
                // Open: on top of the path field, which takes no clicks through it.
                .when(open, |this| this.occlude().shadow_md())
                .when(!open, |this| {
                    this.cursor_pointer()
                        .tooltip(text_tooltip(strings::compact_filter_tooltip(
                            &text,
                            key.as_deref(),
                        )))
                        // On the click (button up), not the press: pressing anywhere in a side
                        // gives the keyboard to its list first.
                        .on_click(move |_, window, cx| {
                            if let Some(f) = opener.upgrade() {
                                f.update(cx, |f, cx| f.focus(window, cx));
                            }
                        })
                })
                .child(filter_box),
        )
        // While it has the keyboard, the search panel hangs under the open box.
        .children(search_panel::layer(view, cx))
        // Folded while filtering: a dot at the button's corner.
        .when(!open && filtering, |this| {
            this.child(
                div()
                    .absolute()
                    .top(dp(4.))
                    .right(dp(4.))
                    .size(dp(6.))
                    .rounded_full()
                    .bg(c.accent),
            )
        })
}
