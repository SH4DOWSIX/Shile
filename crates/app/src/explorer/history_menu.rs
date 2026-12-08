//! The Back and Forward buttons' right-click menus: the places each would lead to, nearest first,
//! so several steps can be taken at once (as in a web browser). The mouse's side buttons and
//! Alt+Left / Alt+Right still take one step.

use gpui::{App, ClickEvent, Entity, Window};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use shile_core::navigation::Stop;

use super::ExplorerView;
use crate::strings;

/// How many places a menu lists (the history itself keeps up to 100).
const MAX_ITEMS: usize = 16;

/// Which button's menu.
#[derive(Clone, Copy)]
pub enum Direction {
    Back,
    Forward,
}

/// Fills `menu` with the places Back (or Forward) leads to, as things stand when it opens.
pub fn build(
    view: &Entity<ExplorerView>,
    direction: Direction,
    menu: PopupMenu,
    cx: &App,
) -> PopupMenu {
    shile_ui::components::note_menu_opened();
    let history = view.read(cx).history();
    let places: Vec<String> = match direction {
        Direction::Back => history.back_list().take(MAX_ITEMS).map(label).collect(),
        Direction::Forward => history.forward_list().take(MAX_ITEMS).map(label).collect(),
    };
    places
        .into_iter()
        .enumerate()
        .fold(menu, |menu, (i, name)| {
            let view = view.clone();
            let steps = i + 1;
            menu.item(PopupMenuItem::new(name).on_click(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| view.step(direction, steps, window, cx));
                },
            ))
        })
}

/// How a stop is named in the menu: the folder's name, "Home" or "Recycle Bin", or the search left
/// there.
fn label(stop: &Stop) -> String {
    let place = strings::place_name(stop.place());
    match stop.left().filter(|left| left.is_search()) {
        Some(left) => strings::search::left_search(&left.text, left.reach, &place),
        None => place,
    }
}
