//! The collection tray in a folder view (Phase 6 task 4, mockup Y1; [`crate::tray`] holds it):
//! gathering the selected items (the toolbar's button, the right-click menu, Ctrl+K, C), and
//! bringing the tray into the folder shown. [`shelf`] draws it under the list.
//!
//! Items packed in an archive and a network computer's shares can't be gathered; nothing can be
//! brought into an archive, a computer's list of shares or a tag's items.

mod shelf;

use std::path::PathBuf;

use gpui::{App, Context, Div, Entity, InteractiveElement as _, IntoElement, Stateful, Window};
use gpui_component::popover::PopoverState;
use shile_ui::components::{IconButton, MenuItem};
use shile_ui::icons::Icon;

use super::ExplorerView;
use crate::file_ops::{self, notices::Notice};
use crate::strings::action_buttons::tooltip;
use crate::strings::tray as text;
use crate::{keymap, shortcut_list, tray};

pub(super) use shelf::render as shelf;

/// Adds the tray's keys to the folder view's element.
pub(super) fn listen(view: Stateful<Div>, cx: &mut Context<ExplorerView>) -> Stateful<Div> {
    view.on_action(cx.listener(|v, _: &keymap::ToggleInTray, w, cx| v.toggle_in_tray(w, cx)))
        .on_action(cx.listener(|v, _: &keymap::CopyTrayHere, w, cx| v.bring_tray(false, w, cx)))
        .on_action(cx.listener(|v, _: &keymap::MoveTrayHere, w, cx| v.bring_tray(true, w, cx)))
        .on_action(cx.listener(|_, _: &keymap::RecycleTray, w, cx| tray::recycle(w, cx)))
        .on_action(cx.listener(|_, _: &keymap::EmptyTray, _, cx| tray::clear(cx)))
}

impl ExplorerView {
    /// Gathers the selected items, or takes them out of the tray if they're all in it.
    pub(super) fn toggle_in_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refuse_item_use(window, cx) {
            return;
        }
        // What can be tagged can be gathered.
        let paths = self.items_to_tag();
        if tray::holds_all(&paths, cx) {
            tray::take_out(paths.iter().map(PathBuf::as_path), cx);
            return;
        }
        let items: Vec<(PathBuf, bool)> = paths
            .into_iter()
            .zip(self.selected_entries())
            .map(|(path, entry)| (path, entry.is_dir()))
            .collect();
        tray::add(&items, window, cx);
    }

    /// Whether the tray can be brought into the folder shown.
    fn takes_tray(&self) -> bool {
        self.shows_folder() && !self.folder.is_server() && !self.in_archive()
    }

    /// Copies or moves the tray's items into the folder shown.
    fn bring_tray(&mut self, moving: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_tray() {
            file_ops::tell(&Notice::plain(text::NOT_A_FOLDER), window, cx);
            return;
        }
        if self.renaming_typing() || self.creating_typing() {
            return;
        }
        let view = cx.entity().downgrade();
        tray::bring(moving, self.folder.path(), view, window, cx);
    }
}

/// What the button or menu row for the selected items says.
fn label(view: &ExplorerView, cx: &App) -> &'static str {
    if tray::holds_all(&view.items_to_tag(), cx) {
        text::TAKE_OUT
    } else {
        text::ADD
    }
}

/// The toolbar's button for the selected items.
pub(super) fn button(
    view: &ExplorerView,
    cx: &mut Context<ExplorerView>,
) -> impl IntoElement + use<> {
    let key = shortcut_list::hint(&keymap::ToggleInTray, cx);
    let tip = tooltip(label(view, cx), key.as_deref());
    IconButton::new("tb-tray", Icon::Tray, tip).on_click(cx.listener(|v, _, window, cx| {
        v.focus.focus(window, cx);
        v.toggle_in_tray(window, cx);
    }))
}

/// The same as a row of the "⋯" menu, which closes when it's chosen.
pub(super) fn row(
    view: &Entity<ExplorerView>,
    popover: &Entity<PopoverState>,
    cx: &App,
) -> MenuItem {
    let item = MenuItem::new("tb-tray", label(view.read(cx), cx)).icon(Icon::Tray);
    let item = match shortcut_list::hint(&keymap::ToggleInTray, cx) {
        Some(key) => item.hint(key),
        None => item,
    };
    let (view, popover) = (view.downgrade(), popover.clone());
    item.on_click(move |_, window, cx| {
        popover.update(cx, |state, cx| state.dismiss(window, cx));
        let done = view.update(cx, |v, cx| {
            v.focus.focus(window, cx);
            v.toggle_in_tray(window, cx);
        });
        if done.is_err() {
            log::debug!("a menu row was clicked after its view closed");
        }
    })
}
