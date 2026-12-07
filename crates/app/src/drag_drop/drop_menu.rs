//! The right-drag menu (Phase 3 task 9c): files dragged with the right mouse button and let go
//! over a folder ask first, as in Explorer: **Copy here**, **Move here**, **Create shortcuts
//! here**, then **Cancel**. Only what that drop could do is offered
//! ([`shile_core::drop_effect::offer`]); the one a left-button drag would have done is in bold.
//! Nothing happens until an item is chosen; Cancel, Escape or a click elsewhere does nothing.
//!
//! The menu is gpui-component's popup menu (themed like Shile's other menus), opened at the spot
//! the files were let go. Each window keeps at most one open ([`OpenMenus`]); the shell draws it
//! over everything else ([`layer`]).

use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{
    AnyElement, App, DismissEvent, Entity, Focusable as _, FontWeight, Global, IntoElement as _,
    ParentElement as _, Pixels, Point, Styled as _, Subscription, Window, WindowId, anchored,
    deferred, div, prelude::FluentBuilder as _,
};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use shile_core::drop_effect::{Effect, Offer};

use super::zones::Zone;
use crate::strings::drag_drop as text;

/// The menu open in a window.
struct Open {
    menu: Entity<PopupMenu>,
    /// Where it opens (the drop's spot, in the window's logical pixels).
    at: Point<Pixels>,
    _dismissed: Subscription,
}

/// The right-drag menu open in each window, if any.
#[derive(Default)]
struct OpenMenus(HashMap<WindowId, Open>);

impl Global for OpenMenus {}

/// Opens the menu for a right-button drop of `sources` on `zone`, at `at`. Choosing an item does
/// what a left-button drop with that effect would ([`super::landing::land`]).
pub(super) fn open(
    zone: Zone,
    sources: Vec<PathBuf>,
    offer: &Offer,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    // Where the keyboard goes back to once the menu closes.
    let back = window.focused(cx);
    let (effects, usual) = (offer.effects.clone(), offer.usual);
    let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
        if let Some(back) = back {
            menu = menu.action_context(back);
        }
        for effect in effects {
            let (zone, sources) = (zone.clone(), sources.clone());
            let label = label(effect);
            let bold = effect == usual;
            let item = PopupMenuItem::element(move |_, _| {
                div()
                    .when(bold, |d| d.font_weight(FontWeight::BOLD))
                    .child(label)
            })
            .on_click(move |_, window, cx| {
                super::landing::land(zone.clone(), sources.clone(), effect, window, cx);
            });
            menu = menu.item(item);
        }
        // Closing the menu is all Cancel does.
        menu.separator()
            .item(PopupMenuItem::new(text::MENU_CANCEL).on_click(|_, _, _| {}))
    });
    let id = window.window_handle().window_id();
    let dismissed = window.subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
        // After the menu's own handling is over, so it isn't dropped while it's busy.
        window.defer(cx, move |window, cx| {
            if let Some(open) = cx.try_global::<OpenMenus>()
                && open.0.contains_key(&id)
            {
                cx.global_mut::<OpenMenus>().0.remove(&id);
            }
            window.refresh();
        });
    });
    menu.focus_handle(cx).focus(window, cx);
    // A window closed with its menu open leaves it behind: forget those.
    let windows: Vec<WindowId> = cx.windows().iter().map(|w| w.window_id()).collect();
    let menus = cx.default_global::<OpenMenus>();
    menus.0.retain(|window, _| windows.contains(window));
    menus.0.insert(
        id,
        Open {
            menu,
            at,
            _dismissed: dismissed,
        },
    );
    window.refresh();
}

/// The menu open in `window`, drawn over everything else, or nothing.
pub fn layer(window: &Window, cx: &App) -> Option<AnyElement> {
    let open = cx
        .try_global::<OpenMenus>()?
        .0
        .get(&window.window_handle().window_id())?;
    Some(
        deferred(
            anchored()
                .position(open.at)
                .snap_to_window_with_margin(
                    shile_ui::metrics::MENU_EDGE_MARGIN.to_pixels(window.rem_size()),
                )
                .child(open.menu.clone()),
        )
        .with_priority(1)
        .into_any_element(),
    )
}

/// An item's words.
fn label(effect: Effect) -> &'static str {
    match effect {
        Effect::Copy => text::MENU_COPY_HERE,
        Effect::Move => text::MENU_MOVE_HERE,
        Effect::Link => text::MENU_LINK_HERE,
        Effect::None => text::MENU_CANCEL,
    }
}
