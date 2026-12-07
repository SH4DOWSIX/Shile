//! A tab's right-click menu (Phase 2 task 3): duplicate, pin or unpin, close it, close the others
//! or those to its right, and reopen the last closed tab.
//!
//! Built on gpui-component's popup menu (themed with the rest). Items that would do nothing for
//! this tab are greyed out. Each item runs its own handler; the shortcut shown beside an item comes
//! from the action it's given, which the menu uses only for that hint.

use gpui::{Context, Entity, Window};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

use super::{Pane, TabId};
use crate::{keymap, strings};

/// Fills `menu` for tab `id` of `pane`, as things stand when it opens.
pub fn build(
    pane: &Entity<Pane>,
    id: TabId,
    menu: PopupMenu,
    _window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(facts) = pane.read(cx).menu_facts(id) else {
        return menu;
    };
    shile_ui::components::note_menu_opened();
    let on = |run: fn(&mut Pane, TabId, &mut Window, &mut Context<Pane>)| {
        let pane = pane.clone();
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
            pane.update(cx, |pane, cx| run(pane, id, window, cx));
        }
    };
    let pin_label = if facts.pinned {
        strings::TAB_MENU_UNPIN
    } else {
        strings::TAB_MENU_PIN
    };
    let close = PopupMenuItem::new(strings::TAB_MENU_CLOSE)
        .on_click(on(|pane, id, window, cx| pane.close(id, window, cx)));
    // Ctrl+W doesn't close pinned tabs, so only offer it as a hint for the others.
    let close = if facts.pinned {
        close
    } else {
        close.action(Box::new(keymap::CloseTab))
    };
    menu.item(
        PopupMenuItem::new(strings::TAB_MENU_DUPLICATE)
            .disabled(!facts.can_duplicate)
            .on_click(on(|pane, id, window, cx| pane.duplicate(id, window, cx))),
    )
    .item(PopupMenuItem::new(pin_label).on_click(if facts.pinned {
        on(|pane, id, _, cx| pane.set_pinned(id, false, cx))
    } else {
        on(|pane, id, _, cx| pane.set_pinned(id, true, cx))
    }))
    .separator()
    .item(close)
    .item(
        PopupMenuItem::new(strings::TAB_MENU_CLOSE_OTHERS)
            .disabled(!facts.others_to_close)
            .on_click(on(|pane, id, window, cx| pane.close_others(id, window, cx))),
    )
    .item(
        PopupMenuItem::new(strings::TAB_MENU_CLOSE_RIGHT)
            .disabled(!facts.right_to_close)
            .on_click(on(|pane, id, window, cx| {
                pane.close_to_right(id, window, cx)
            })),
    )
    .separator()
    .item(
        PopupMenuItem::new(strings::TAB_MENU_REOPEN)
            .disabled(!facts.can_reopen)
            .action(Box::new(keymap::ReopenClosedTab))
            .on_click(on(|pane, _, window, cx| pane.reopen_closed(window, cx))),
    )
}
