//! The toolbar's sort button (Phase 2 task 10b): its menu lists every sort key, with a tick on the
//! one in use, then Ascending / Descending, so a folder can be sorted without the column headings
//! (and by columns that are hidden). Each key shows its shortcut (Ctrl+K, 1 to 7, in the menu's
//! order). The menu stays open, so a key and a direction can be chosen
//! in a row. What a choice does to the order lives in [`SortOrder::chosen`] and
//! [`SortOrder::with_descending`]; the order is remembered for the folder like a heading click.

use gpui::{Anchor, Context, Entity, IntoElement, ParentElement as _, Styled as _, Window};
use gpui_component::popover::{Popover, PopoverState};
use gpui_component::v_flex;
use shile_core::columns::ColumnId;
use shile_core::sort::{SortKey, SortOrder};
use shile_ui::components::{IconButton, MenuItem, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::dp;

use super::{ExplorerView, columns};
use crate::{keymap, shortcut_list, strings};

/// The toolbar's sort button and its menu, acting on `view`.
pub fn button(view: Entity<ExplorerView>) -> impl IntoElement {
    Popover::new("sort-menu")
        .anchor(Anchor::TopRight)
        .trigger(IconButton::new(
            "sort-button",
            Icon::Sort,
            strings::TOOLTIP_SORT,
        ))
        .content(move |_, _, cx| menu(&view, cx))
}

/// The column heading that names `key` in the menu.
pub(super) fn key_label(key: SortKey) -> &'static str {
    let id = ColumnId::ALL
        .into_iter()
        .find(|id| id.sort_key() == key)
        .unwrap_or(ColumnId::Name);
    columns::label(id)
}

fn menu(view: &Entity<ExplorerView>, cx: &mut Context<PopoverState>) -> impl IntoElement + use<> {
    let order = view.read(cx).list_order();
    let keys = SortKey::ALL.map(|key| {
        let view = view.clone();
        let item = MenuItem::new(("sort-key", key as usize), key_label(key))
            .checked(order.key == key)
            .on_click(move |_, window, cx| choose(&view, |o| o.chosen(key), window, cx));
        with_hint(item, &keymap::SortBy(key), cx)
    });
    let directions = [
        ("sort-ascending", strings::SORT_ASCENDING, false),
        ("sort-descending", strings::SORT_DESCENDING, true),
    ]
    .map(|(id, label, descending)| {
        let view = view.clone();
        MenuItem::new(id, label)
            .checked(order.descending == descending)
            .on_click(move |_, window, cx| {
                choose(&view, |o| o.with_descending(descending), window, cx);
            })
    });
    v_flex()
        .w(dp(220.))
        .gap(dp(2.))
        .child(menu_heading(strings::SORT_MENU_BY, cx))
        .children(keys)
        .child(div_gap())
        .child(menu_heading(strings::SORT_MENU_ORDER, cx))
        .children(directions)
}

/// `item` with the shortcut that does the same, if there is one.
fn with_hint(item: MenuItem, action: &dyn gpui::Action, cx: &gpui::App) -> MenuItem {
    match shortcut_list::hint(action, cx) {
        Some(hint) => item.hint(hint),
        None => item,
    }
}

/// A little room between the menu's two groups.
fn div_gap() -> impl IntoElement {
    gpui::div().h(dp(4.))
}

/// Sorts `view` in the order `change` makes of its current one; the menu redraws with new ticks.
fn choose(
    view: &Entity<ExplorerView>,
    change: impl FnOnce(SortOrder) -> SortOrder,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    view.update(cx, |view, cx| {
        let order = change(view.list_order());
        view.set_sort(order, cx);
    });
    window.refresh();
}
