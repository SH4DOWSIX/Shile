//! The toolbar's file buttons (Phase 3 task 14; owner picked mockup T1, changing with the
//! selection; DESIGN.md "Toolbar"). They sit between the path field and the filter box.
//!
//! - **Nothing selected:** Paste and New folder, each with its icon and words.
//! - **Something selected:** icon-only Move to (a small menu: a new folder, or one of the
//!   favorites), Cut, Copy, Rename (for several, the batch rename card) and Delete (to the
//!   Recycle Bin), and Tag (colour tags, [`super::tagging`])
//!   and Add to tray ([`super::tray`]). Tooltips give the name and the key that does the same.
//! - **Split side by side** (owner, 2026-12-05): the same choices fold into one "⋯" button and
//!   its menu, so the path field keeps its room.
//!
//! Every button does exactly what its key or menu entry does (the same methods, with the same
//! checks), so nothing here changes a file in its own way. Moving into a favorite goes the way of
//! a paste or a drop ([`ExplorerView::bring_in`]): asked about names already taken, one Ctrl+Z
//! takes it back, and a folder is never moved into itself (`shile_core::file_ops::plan`).
//! Not shown on the Home page, in the Recycle Bin (it has its own strip) or in a computer's list
//! of shared folders (nothing there can be cut, pasted or made).

use std::path::PathBuf;

use gpui::{
    Anchor, AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_component::popover::{Popover, PopoverState};
use gpui_component::{h_flex, v_flex};
use shile_core::drop_effect::Effect;
use shile_ui::ActiveColors as _;
use shile_ui::components::{IconButton, LabelButton, MenuItem, menu_heading};
use shile_ui::icons::Icon;
use shile_ui::metrics::{self, dp};

use super::{ExplorerView, tagging, tray};
use crate::strings::action_buttons as text;
use crate::{favorites, keymap, shortcut_list, sidebar};

/// Which buttons show, from what the view shows and how many items are selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// No buttons (Home, the Bin, a computer's shared folders).
    None,
    /// Paste and New folder.
    NothingSelected,
    /// Move to, Cut, Copy, Rename, Delete.
    Selected,
}

impl Shown {
    /// What `view` gets as things stand.
    fn in_view(view: &ExplorerView) -> Self {
        let selected = view.selection.count();
        // A tag's items (or those found from the Home page) can be acted on, but there's no folder
        // to paste or make one in.
        let usable = view.shows_folder() || (view.shows_list() && selected > 0);
        Self::of(
            usable,
            view.folder.is_server() || view.in_archive(),
            selected,
        )
    }

    fn of(shows_folder: bool, server: bool, selected: usize) -> Self {
        match (shows_folder && !server, selected) {
            (false, _) => Self::None,
            (true, 0) => Self::NothingSelected,
            (true, _) => Self::Selected,
        }
    }

    /// The plain buttons, in order (Move to, which has a menu of its own, comes before them).
    fn buttons(self) -> &'static [Button] {
        match self {
            Self::None => &[],
            Self::NothingSelected => &[Button::Paste, Button::NewFolder],
            Self::Selected => &[Button::Cut, Button::Copy, Button::Rename, Button::Delete],
        }
    }
}

/// One file button, wherever it's drawn (on the toolbar or as a row of the "⋯" menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Paste,
    NewFolder,
    Cut,
    Copy,
    Rename,
    Delete,
}

type Run = fn(&mut ExplorerView, &mut Window, &mut Context<ExplorerView>);

impl Button {
    fn id(self) -> &'static str {
        match self {
            Self::Paste => "tb-paste",
            Self::NewFolder => "tb-new-folder",
            Self::Cut => "tb-cut",
            Self::Copy => "tb-copy",
            Self::Rename => "tb-rename",
            Self::Delete => "tb-delete",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Paste => Icon::Paste,
            Self::NewFolder => Icon::NewFolder,
            Self::Cut => Icon::Cut,
            Self::Copy => Icon::Copy,
            Self::Rename => Icon::Rename,
            Self::Delete => Icon::Delete,
        }
    }

    /// Its name, as a tooltip names it.
    fn name(self) -> &'static str {
        match self {
            Self::Paste => text::PASTE,
            Self::NewFolder => text::NEW_FOLDER,
            Self::Cut => text::CUT,
            Self::Copy => text::COPY,
            Self::Rename => text::RENAME,
            Self::Delete => text::DELETE,
        }
    }

    /// Its words as a row of the "⋯" menu.
    fn row_label(self) -> &'static str {
        match self {
            Self::Delete => text::DELETE_ROW,
            other => other.name(),
        }
    }

    /// The key action that does the same (for the tooltip or the menu's hint).
    fn action(self) -> &'static dyn gpui::Action {
        match self {
            Self::Paste => &keymap::PasteHere,
            Self::NewFolder => &keymap::NewFolder,
            Self::Cut => &keymap::CutSelected,
            Self::Copy => &keymap::CopySelected,
            Self::Rename => &keymap::RenameSelected,
            Self::Delete => &keymap::DeleteSelected,
        }
    }

    /// What it does: the very method its key calls.
    fn run(self) -> Run {
        match self {
            Self::Paste => |v, w, cx| v.paste(w, cx),
            Self::NewFolder => |v, w, cx| v.start_creating(true, w, cx),
            Self::Cut => |v, w, cx| v.put_selection(true, w, cx),
            Self::Copy => |v, w, cx| v.put_selection(false, w, cx),
            Self::Rename => |v, w, cx| v.start_rename(w, cx),
            Self::Delete => |v, w, cx| v.recycle_selected(w, cx),
        }
    }

    /// The button on the toolbar: labelled with nothing selected, icon-only otherwise.
    fn on_toolbar(self, shown: Shown, view: &Entity<ExplorerView>, cx: &App) -> AnyElement {
        let tip = text::tooltip(
            self.name(),
            shortcut_list::hint(self.action(), cx).as_deref(),
        );
        let click = act(view, None, self.run());
        match shown {
            Shown::NothingSelected => LabelButton::new(self.id(), self.icon(), self.name(), tip)
                .on_click(click)
                .into_any_element(),
            _ => IconButton::new(self.id(), self.icon(), tip)
                .on_click(click)
                .into_any_element(),
        }
    }

    /// The button as a row of the "⋯" menu, which closes when it's chosen.
    fn in_menu(
        self,
        view: &Entity<ExplorerView>,
        popover: &Entity<PopoverState>,
        cx: &App,
    ) -> MenuItem {
        let item = MenuItem::new(self.id(), self.row_label())
            .icon(self.icon())
            .on_click(act(view, Some(popover.clone()), self.run()));
        match shortcut_list::hint(self.action(), cx) {
            Some(hint) => item.hint(hint),
            None => item,
        }
    }
}

/// The buttons for `view`, as things stand (nothing at all where they don't apply).
pub fn render(view: &ExplorerView, cx: &mut Context<ExplorerView>) -> impl IntoElement + use<> {
    let shown = Shown::in_view(view);
    let entity = cx.entity();
    let row = h_flex().flex_none().gap(dp(2.)).pl(dp(6.));
    if shown == Shown::None {
        return row;
    }
    if super::toolbar::folds(view.role().mode) {
        return row.child(more_button(entity));
    }
    let buttons: Vec<_> = shown
        .buttons()
        .iter()
        .map(|button| button.on_toolbar(shown, &entity, cx))
        .collect();
    row.when(shown == Shown::Selected, |row| {
        row.child(move_to_button(entity.clone()))
    })
    .children(buttons)
    .when(shown == Shown::Selected, |row| {
        row.child(tagging::button(entity))
            .child(tray::button(view, cx))
    })
}

/// A click handler that closes `popover` (if it came from a menu), gives the list the keyboard
/// back (so keys go on working after a click), then does `run` on the view.
fn act(
    view: &Entity<ExplorerView>,
    popover: Option<Entity<PopoverState>>,
    run: Run,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |_, window, cx| {
        if let Some(popover) = &popover {
            close(popover, window, cx);
        }
        let done = view.update(cx, |v, cx| {
            v.focus.focus(window, cx);
            run(v, window, cx);
        });
        if done.is_err() {
            log::debug!("a toolbar button was clicked after its view closed");
        }
    }
}

/// The "⋯" button (side-by-side split): every file button as a menu row.
fn more_button(view: Entity<ExplorerView>) -> impl IntoElement {
    Popover::new("file-actions-menu")
        .anchor(Anchor::TopRight)
        .trigger(IconButton::new("tb-more", Icon::More, text::MORE))
        .content(move |_, window, cx| more_menu(&view, window, cx))
}

/// The "⋯" menu, as things stand when drawn: the buttons' rows, then (with something selected)
/// the Move to choices.
fn more_menu(
    view: &Entity<ExplorerView>,
    window: &Window,
    cx: &mut Context<PopoverState>,
) -> impl IntoElement + use<> {
    let popover = cx.entity();
    let shown = Shown::in_view(view.read(cx));
    let rows: Vec<_> = shown
        .buttons()
        .iter()
        .map(|button| button.in_menu(view, &popover, cx))
        .collect();
    // It's long: in a short window it scrolls.
    let room = window.viewport_size().height - metrics::to_px(dp(130.), window);
    v_flex()
        .id("file-actions")
        .max_h(room)
        .overflow_y_scroll()
        .w(dp(240.))
        .gap(dp(2.))
        .children(rows)
        .when(shown == Shown::Selected, |menu| {
            menu.child(tray::row(view, &popover, cx))
                .child(div().h(dp(4.)))
                .children(move_to_rows(view, &popover, cx))
                .child(div().h(dp(4.)))
                .children(tagging::rows(view, cx))
        })
}

/// Move to: an icon button opening a small menu of where to.
fn move_to_button(view: Entity<ExplorerView>) -> impl IntoElement {
    Popover::new("move-to-menu")
        .anchor(Anchor::TopLeft)
        .trigger(IconButton::new("tb-move-to", Icon::MoveTo, text::MOVE_TO))
        .content(move |_, _, cx| {
            let popover = cx.entity();
            v_flex()
                .w(dp(240.))
                .gap(dp(2.))
                .children(move_to_rows(&view, &popover, cx))
        })
}

/// The Move to choices: a heading, "New folder…", then the favorites other than the folder shown
/// (or a note when there are none). Shared by the Move to menu and the "⋯" menu.
fn move_to_rows(
    view: &Entity<ExplorerView>,
    popover: &Entity<PopoverState>,
    cx: &App,
) -> Vec<AnyElement> {
    // `None` in a tag's list: its items come from several folders.
    let here = view.read(cx).place().folder().cloned();
    let targets: Vec<_> = favorites::shown(cx)
        .into_iter()
        .filter(|f| Some(&f.location) != here.as_ref())
        .collect();
    let mut rows = vec![menu_heading(text::MOVE_TO_HEADING, cx).into_any_element()];
    if here.is_some() {
        rows.push({
            let (view, popover) = (view.clone(), popover.clone());
            MenuItem::new("move-to-new", text::MOVE_TO_NEW_FOLDER)
                .icon(Icon::NewFolder)
                .on_click(move |_, window, cx| {
                    close(&popover, window, cx);
                    view.update(cx, |v, cx| {
                        v.focus.focus(window, cx);
                        let items = v.paths_of(&v.selected_entries());
                        v.start_moving_into_new(items, window, cx);
                    });
                })
                .into_any_element()
        });
        rows.push(div().h(dp(4.)).into_any_element());
        rows.push(menu_heading(text::MOVE_TO_FAVORITES, cx).into_any_element());
    }
    if targets.is_empty() {
        rows.push(
            div()
                .px(dp(8.))
                .py(dp(4.))
                .text_size(metrics::TEXT_SMALL)
                .text_color(cx.colors().faint)
                .child(text::MOVE_TO_NO_FAVORITES)
                .into_any_element(),
        );
    }
    rows.extend(targets.into_iter().map(|favorite| {
        let (view, popover) = (view.clone(), popover.clone());
        let icon = favorite.known.map_or(Icon::Folder, sidebar::folder_icon);
        let dest = favorite.location.path();
        MenuItem::new(("move-to-favorite", favorite.index), favorite.label)
            .icon(icon)
            .on_click(move |_, window, cx| {
                close(&popover, window, cx);
                let dest = dest.clone();
                view.update(cx, |v, cx| v.move_selection_to(dest, window, cx));
            })
            .into_any_element()
    }));
    rows
}

fn close(popover: &Entity<PopoverState>, window: &mut Window, cx: &mut App) {
    popover.update(cx, |state, cx| state.dismiss(window, cx));
}

impl ExplorerView {
    /// Moves the selected items into `dest` (Move to ▸ a favorite), as a paste of a cut there
    /// would: asked about names already taken, one Ctrl+Z takes it back.
    fn move_selection_to(&mut self, dest: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if !self.shows_list()
            || self.folder.is_server()
            || self.items_in_archive()
            || self.renaming_typing()
            || self.creating_typing()
        {
            return;
        }
        let sources = self.paths_of(&self.selected_entries());
        if sources.is_empty() || self.place().folder().is_some_and(|f| dest == f.path()) {
            return;
        }
        self.bring_in(Effect::Move, sources, dest, None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_and_new_folder_show_with_nothing_selected() {
        let shown = Shown::of(true, false, 0);
        assert_eq!(shown, Shown::NothingSelected);
        assert_eq!(shown.buttons(), [Button::Paste, Button::NewFolder]);
    }

    #[test]
    fn the_same_buttons_show_for_one_item_and_for_several() {
        assert_eq!(Shown::of(true, false, 1), Shown::Selected);
        assert_eq!(Shown::of(true, false, 3), Shown::Selected);
        assert_eq!(
            Shown::Selected.buttons(),
            [Button::Cut, Button::Copy, Button::Rename, Button::Delete]
        );
    }

    #[test]
    fn no_buttons_where_files_cant_change() {
        // Home and the Recycle Bin don't show a folder; a computer's shares can't be changed.
        assert_eq!(Shown::of(false, false, 2), Shown::None);
        assert_eq!(Shown::of(true, true, 0), Shown::None);
        assert_eq!(Shown::of(true, true, 2), Shown::None);
        assert!(Shown::None.buttons().is_empty());
    }
}
