//! The file list's right-click menu (Phase 3 task 10): Windows' full menu, as Explorer's "Show
//! more options" one, with Shile's own entries at the top. The menu key and Shift+F10 open it
//! from the keyboard ([`keyboard`]).
//!
//! A right-click on a row selects it first (unless it's already selected, so a selection keeps
//! together, as in Explorer); on the list's empty space it clears the selection and shows the
//! folder's own menu (New, Paste, Properties…). Shift adds Windows' extra entries. The menu
//! opens as the button comes up, as Explorer's does. Nothing opens while a name is typed in the
//! list (the right-click would end the typing).
//!
//! The menu is shown by a separate helper process ([`shile_platform::shell_menu`], S8), on a
//! helper thread here, so the window never waits for it. When it closes:
//!
//! - Shile's own entries ([`own`]) act on the item right-clicked (or the folder shown); on the
//!   empty space they also sort, change the view, refresh, undo and redo, as Explorer's do.
//! - Windows' entries that Shile carries out itself ([`TakenVerb`]: open, cut, copy, paste,
//!   delete, rename, copy as path, new folder) go through Shile's own commands, so they can be
//!   undone and ask before replacing anything. They act on what the menu was for: if the folder
//!   or the selection changed while it was open, nothing is done (S5).
//! - Every other entry has already been run by the helper.
//!
//! The sidebar's rows (drives, network places, favorites, the tree's folders) get the same menu
//! for their folder, shown and carried out here too ([`sidebar`]).

mod keyboard;
mod own;
mod sidebar;

use std::path::PathBuf;

use gpui::{App, Context, Modifiers, Window};
use shile_core::shell_menu::{Choice, TakenVerb};
use shile_core::{Entry, Location, Place};
use shile_platform::shell_menu::MenuError;

use super::elsewhere::{open_explorer, open_terminal};
use super::{ExplorerEvent, ExplorerView, view_options};
use crate::file_ops::{self, notices::Notice};
use crate::strings::context_menu as text;
use crate::{favorites, settings, tags, tray, windows_menu};
use own::{Own, Snapshot};

pub(crate) use keyboard::keyboard_point;
pub use sidebar::sidebar_menus;

/// Where Windows' Paste puts things: into the one folder the menu is for, or the folder shown
/// for its empty space. `None` for other items (Windows offers no Paste there).
fn paste_destination(asked: &Asked) -> Option<PathBuf> {
    match asked.items.as_slice() {
        [] => Some(asked.folder.path()),
        [one] if asked.into_folder => Some(one.clone()),
        _ => None,
    }
}

/// What a menu was opened for, to check it still holds when the choice comes back.
struct Asked {
    /// The folder shown.
    folder: Location,
    /// The items, in the folder shown (empty: its empty space).
    items: Vec<PathBuf>,
    /// The menu is for one item, which opens as a folder (Windows' Paste goes into it).
    into_folder: bool,
    /// The one folder Shile's own entries are about: the item, or the folder shown.
    target: Option<Location>,
    /// How things stood when the menu opened (what Undo said it would undo, which switches
    /// were ticked).
    snapshot: Snapshot,
    /// For one search result: the folder it's in and its name (Open file location).
    located: Option<(Location, String)>,
}

impl ExplorerView {
    /// A right-click on row `row`.
    pub(super) fn row_right_click(
        &mut self,
        row: usize,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.menu_usable() || self.rows.get(row).is_none() {
            return;
        }
        self.focus.focus(window, cx);
        self.held_click = None;
        if !self.selection.is_selected(row) {
            self.selection.click(row);
            cx.notify();
        }
        let items = self.selected_entries();
        self.open_menu(&items, held.shift, None, window, cx);
    }

    /// A right-click on the list's empty space: the folder's own menu.
    pub(super) fn space_right_click(
        &mut self,
        held: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.menu_usable() {
            return;
        }
        self.clear_selection(window, cx);
        self.open_menu(&[], held.shift, None, window, cx);
    }

    /// The menu for what's selected, at the pointer (a column view's side-column item, once its
    /// folder is shown with it selected).
    pub(super) fn selection_menu(
        &mut self,
        extended: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.menu_usable() {
            return;
        }
        self.focus.focus(window, cx);
        let items = self.selected_entries();
        self.open_menu(&items, extended, None, window, cx);
    }

    /// Whether a right-click opens a menu: not on the Home page or in the Recycle Bin, nor while a name is typed.
    pub(super) fn menu_usable(&self) -> bool {
        // Windows knows nothing inside an archive to make a menu for.
        self.shows_list()
            && !self.items_in_archive()
            && !self.renaming_typing()
            && !self.creating_typing()
    }

    /// Asks the helper for the menu for `items` (or the folder's empty space), at `at` (screen
    /// pixels), or at the pointer.
    fn open_menu(
        &mut self,
        items: &[Entry],
        extended: bool,
        at: Option<(i32, i32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A tag's items have no folder of their own, so their empty space has no menu.
        if items.is_empty() && !self.shows_folder() {
            return;
        }
        let folder = self.folder.clone();
        let paths = self.paths_of(items);
        let target = match items {
            [] => Some(folder.clone()),
            [one] if one.opens_as_folder() => one.location_in(&folder),
            _ => None,
        };
        let favorite = target
            .as_ref()
            .map(|target| favorites::contains(target, cx));
        let settings = settings::current(cx);
        let snapshot = Snapshot {
            favorite,
            terminal: target.as_ref().is_some_and(|target| !target.is_server()),
            empty_space: items.is_empty(),
            movable: !self.folder.is_server(),
            no_folder: !self.shows_folder(),
            tags: (!self.folder.is_server()).then(|| own::TagsShown {
                on_all: tags::on_all(&paths, cx),
                any: paths.iter().any(|path| !tags::of(path, cx).is_empty()),
            }),
            in_tray: tray::holds_all(&paths, cx),
            result: self.spans_folders() && items.len() == 1,
            order: self.list_order(),
            density: settings.row_density,
            shaded: settings.shade_alternate_rows,
            hidden: settings.show_hidden,
            protected: settings.show_protected_files,
            extensions: !settings.hide_extensions,
            undo: file_ops::next_undo(cx),
            redo: file_ops::next_redo(cx),
        };
        let own = own::to_items(&own::layout(&snapshot), &snapshot, cx);
        let request = windows_menu::request(&folder.path(), &paths, extended, own, at, window, cx);
        let Some(request) = request else {
            return;
        };
        let located = match items {
            [one] if self.spans_folders() => one
                .folder_in(&folder)
                .map(|holder| (holder, one.name.clone())),
            _ => None,
        };
        let asked = Asked {
            located,
            folder,
            into_folder: matches!(items, [one] if one.opens_as_folder()),
            items: paths,
            target,
            snapshot,
        };
        windows_menu::show(request, window, cx, move |view, closed, window, cx| {
            view.menu_closed(&asked, closed, window, cx);
        });
    }

    /// The menu closed with `closed`.
    fn menu_closed(
        &mut self,
        asked: &Asked,
        closed: Result<Choice, MenuError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match closed {
            Ok(Choice::Nothing | Choice::Windows(_)) => {}
            Ok(Choice::Own(id)) => match Own::from_id(id) {
                Some(own) => self.do_own(own, asked, window, cx),
                None => log::warn!("the menu answered with an unknown entry {id}"),
            },
            Ok(Choice::Taken(verb)) => match TakenVerb::from_verb(&verb) {
                Some(taken) => self.do_taken(taken, asked, window, cx),
                None => log::warn!("the menu answered with an unknown verb {verb:?}"),
            },
            Err(e) => windows_menu::couldnt_show(&e, window, cx),
        }
    }

    /// One of Shile's own entries.
    fn do_own(&mut self, own: Own, asked: &Asked, window: &mut Window, cx: &mut Context<Self>) {
        let target = asked.target.clone();
        match (own, target) {
            (Own::OpenLocation, _) => {
                if let Some((holder, name)) = asked.located.clone() {
                    self.navigate_and_select(holder, name, window, cx);
                }
            }
            (Own::OpenInNewTab, Some(target)) => {
                cx.emit(ExplorerEvent::OpenInNewTab(Place::Folder(target)));
            }
            (Own::OpenOnOtherSide, Some(target)) => {
                cx.emit(ExplorerEvent::OpenOnOtherSide(Place::Folder(target)));
            }
            (Own::OpenInTerminal, Some(target)) => open_terminal(target.path(), window, cx),
            (Own::OpenInExplorer, Some(target)) => open_explorer(target.path(), window, cx),
            (Own::AddToFavorites | Own::RemoveFromFavorites, Some(target)) => {
                set_favorite(&target, own == Own::AddToFavorites, cx);
            }
            (Own::CopyPath, _) => {
                if self.still_holds(asked) {
                    self.copy_path(window, cx);
                } else {
                    self.changed_meanwhile(window, cx);
                }
            }
            (Own::MoveToNewFolder, _) => {
                if self.still_holds(asked) {
                    self.start_moving_into_new(asked.items.clone(), window, cx);
                } else {
                    self.changed_meanwhile(window, cx);
                }
            }
            (Own::Compress, _) => {
                if self.still_holds(asked) {
                    self.compress_selected(window, cx);
                } else {
                    self.changed_meanwhile(window, cx);
                }
            }
            (Own::Tag(_) | Own::ClearTags | Own::Tray, _) if !self.still_holds(asked) => {
                self.changed_meanwhile(window, cx);
            }
            (Own::Tag(tag), _) => self.toggle_tag(tag, cx),
            (Own::ClearTags, _) => self.clear_tags(cx),
            // As the menu said, even if the tray changed meanwhile.
            (Own::Tray, _) => {
                if tray::holds_all(&asked.items, cx) == asked.snapshot.in_tray {
                    self.toggle_in_tray(window, cx);
                }
            }
            (Own::Refresh, _) => self.refresh(window, cx),
            (Own::Undo | Own::Redo, _) => self.step_from_menu(own == Own::Undo, asked, window, cx),
            (Own::SortBy(_) | Own::SortAscending | Own::SortDescending, _) => {
                // The order of the folder the menu was for, not of one opened since.
                if self.folder != asked.folder {
                    self.changed_meanwhile(window, cx);
                    return;
                }
                let order = self.list_order();
                let order = match own {
                    Own::SortBy(key) => order.chosen(key),
                    _ => order.with_descending(own == Own::SortDescending),
                };
                self.set_sort(order, cx);
            }
            (Own::Density(density), _) => view_options::set_density(density, cx),
            // A switch is turned the other way from how the menu showed it (as a favorite entry
            // is), even if it changed meanwhile.
            (Own::ToggleShading, _) => {
                if settings::current(cx).shade_alternate_rows == asked.snapshot.shaded {
                    view_options::toggle_shading(cx);
                }
            }
            (Own::ToggleHidden, _) => {
                if settings::current(cx).show_hidden == asked.snapshot.hidden {
                    view_options::toggle_hidden(cx);
                }
            }
            (Own::ToggleProtected, _) => {
                if settings::current(cx).show_protected_files == asked.snapshot.protected {
                    view_options::toggle_protected(cx);
                }
            }
            (Own::ToggleExtensions, _) => {
                if settings::current(cx).hide_extensions != asked.snapshot.extensions {
                    view_options::toggle_extensions(cx);
                }
            }
            // The sidebar's own entries never come from the list's menu.
            (
                Own::HideFromSidebar
                | Own::RenameFavorite
                | Own::RestoreWindowsFolders
                | Own::SidebarSettings,
                _,
            ) => log::warn!("{own:?} chosen from the file list's menu"),
            (
                Own::OpenInNewTab
                | Own::OpenOnOtherSide
                | Own::OpenInTerminal
                | Own::OpenInExplorer
                | Own::AddToFavorites
                | Own::RemoveFromFavorites,
                None,
            ) => {
                log::warn!("{own:?} chosen for a menu without a folder");
            }
        }
    }

    /// The menu's Undo or Redo: does it only if it would still undo (or redo) what it said.
    fn step_from_menu(
        &mut self,
        undo: bool,
        asked: &Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (said, now) = if undo {
            (asked.snapshot.undo, file_ops::next_undo(cx))
        } else {
            (asked.snapshot.redo, file_ops::next_redo(cx))
        };
        if said != now {
            file_ops::tell(&Notice::plain(text::STEP_CHANGED_MEANWHILE), window, cx);
        } else if undo {
            file_ops::undo(window, cx);
        } else {
            file_ops::redo(window, cx);
        }
    }

    /// One of Windows' entries that Shile carries out itself.
    fn do_taken(
        &mut self,
        taken: TakenVerb,
        asked: &Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.still_holds(asked) {
            self.changed_meanwhile(window, cx);
            return;
        }
        match taken {
            TakenVerb::Open => self.open_items(window, cx),
            TakenVerb::Cut => self.put_selection(true, window, cx),
            TakenVerb::Copy => self.put_selection(false, window, cx),
            // On a folder, Windows pastes into it; on the empty space, into the folder shown.
            TakenVerb::Paste => match paste_destination(asked) {
                Some(dest) => self.paste_into(dest, window, cx),
                None => log::warn!("Paste chosen for items that aren't one folder"),
            },
            TakenVerb::Delete => self.recycle_selected(window, cx),
            TakenVerb::Rename => self.start_rename(window, cx),
            TakenVerb::NewFolder => self.start_creating(true, window, cx),
        }
    }

    /// Windows' Open for the selection: one item opens as a double-click would; with several,
    /// folders open in new tabs and files with their programs.
    fn open_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.selected_entries();
        if let [one] = items.as_slice() {
            self.open_entry(one, window, cx);
            return;
        }
        let dir = self.folder.path();
        for item in items {
            if item.opens_as_folder() {
                if let Some(child) = item.location_in(&self.folder) {
                    cx.emit(ExplorerEvent::OpenInNewTab(child.into()));
                }
            } else {
                self.open_file(item.path_in(&dir), item.name.clone(), window, cx);
            }
        }
    }

    /// Whether the folder shown and its selection are still what the menu was for.
    fn still_holds(&self, asked: &Asked) -> bool {
        self.folder == asked.folder && self.paths_of(&self.selected_entries()) == asked.items
    }

    fn changed_meanwhile(&self, window: &mut Window, cx: &mut Context<Self>) {
        file_ops::tell(&Notice::plain(text::CHANGED_MEANWHILE), window, cx);
    }
}

/// Makes `folder` a favorite (`wanted`) or not. A menu's entry was worded as add or remove: it
/// does that, even if it changed meanwhile.
fn set_favorite(folder: &Location, wanted: bool, cx: &mut App) {
    if favorites::contains(folder, cx) != wanted {
        favorites::toggle(folder, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_goes_into_the_folder_right_clicked_or_the_one_shown() {
        let shown = Location::parse(r"C:\sandbox", None).expect("a path");
        let asked = |items: &[&str], into_folder| Asked {
            folder: shown.clone(),
            items: items.iter().map(PathBuf::from).collect(),
            into_folder,
            target: None,
            snapshot: Snapshot::default(),
            located: None,
        };
        // The empty space: the folder shown.
        assert_eq!(
            paste_destination(&asked(&[], false)),
            Some(PathBuf::from(r"C:\sandbox"))
        );
        // A folder, by its exact path (even one whose name can't be shown as text).
        assert_eq!(
            paste_destination(&asked(&[r"C:\sandbox\inbox"], true)),
            Some(PathBuf::from(r"C:\sandbox\inbox"))
        );
        // A file, or several items: nowhere.
        assert_eq!(
            paste_destination(&asked(&[r"C:\sandbox\a.txt"], false)),
            None
        );
        assert_eq!(
            paste_destination(&asked(&[r"C:\sandbox\a", r"C:\sandbox\b"], true)),
            None
        );
    }
}
