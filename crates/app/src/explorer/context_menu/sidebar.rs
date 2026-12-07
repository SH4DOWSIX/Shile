//! The sidebar's right-click menu (Phase 3 task 10d; the owner chose Windows' menu for every kind
//! of row, 2026-12-04): Windows' full menu for a drive, network place, favorite or folder in the
//! tree, as Explorer's navigation pane shows it, with Shile's own entries on top. The sidebar has
//! no view of its own, so the folder view of the side in use shows it and carries out the choice:
//!
//! - Shile's entries ([`layout`]): Open in new tab, Open on the other side, Open in Terminal (not
//!   for a network computer), Open in File Explorer, Add to / Remove from favorites; a favorite has Rename favorite,
//!   Remove from favorites and, when one is missing, Restore Windows folders instead; drives and
//!   network places add Hide from sidebar and Sidebar settings…. Copy path always comes last.
//!   No shortcuts are written beside them: Shile's keys act on the list, not the sidebar.
//! - Windows' entries Shile does itself act on that folder: Open (here), Cut, Copy, Paste (into
//!   it), Delete (to the Recycle Bin, as Del), Copy as path; Rename opens the folder above with
//!   the folder's name field open, and New ▸ Folder opens the folder with a new folder's naming
//!   row ([`super::super::after_load`]). Both can be undone, as in the list.
//! - Rename and Delete are left out of the menus of drives, network places and favorites: a
//!   drive's Rename would change its label, and a favorite's Delete would bin the real folder
//!   when Remove from favorites is what's meant.
//! - Every other entry (Properties, Eject, add-ons) is run by the helper, as in the list.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Context, Entity, Window};
use shile_core::Place;
use shile_core::file_ops::Request;
use shile_core::shell_menu::{Choice, OwnItem, TakenVerb};
use shile_core::sidebar_layout::Section;
use shile_platform::shell_menu::MenuError;

use super::super::after_load::Then;
use super::super::copy_paste::copy_paths;
use super::own::{self, Item, Own, Snapshot, plain};
use super::{ExplorerEvent, ExplorerView, open_explorer, open_terminal, set_favorite};
use crate::arrangement::Arranged as _;
use crate::sidebar::{MenuFor, OnMenu, OnRename};
use crate::windows_menu;
use crate::{clipboard, favorites};

/// Windows' entries left out of a drive's, network place's or favorite's menu.
const NOT_FOR_PLACES: [&str; 2] = ["rename", "delete"];

/// Which kind of sidebar row a menu is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// A folder in a drive's tree.
    Folder,
    /// A drive or network place.
    Place,
    Favorite,
}

impl Row {
    fn of(menu_for: &MenuFor) -> Self {
        match menu_for {
            MenuFor::Folder(_) => Self::Folder,
            MenuFor::Place(_) => Self::Place,
            MenuFor::Favorite(..) => Self::Favorite,
        }
    }
}

/// What decides a sidebar menu's own entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    row: Row,
    /// The folder is a favorite.
    favorite: bool,
    /// A terminal can start in it (it isn't a network computer).
    terminal: bool,
    /// One of Windows' main folders was removed from the favorites.
    restorable: bool,
}

/// Shile's entries for a sidebar row's menu.
fn layout(s: &Shape) -> Vec<Item> {
    let mut items = vec![plain(Own::OpenInNewTab), plain(Own::OpenOnOtherSide)];
    if s.terminal {
        items.push(plain(Own::OpenInTerminal));
    }
    items.push(plain(Own::OpenInExplorer));
    match s.row {
        Row::Favorite => {
            items.extend([plain(Own::RenameFavorite), plain(Own::RemoveFromFavorites)]);
            if s.restorable {
                items.push(plain(Own::RestoreWindowsFolders));
            }
        }
        Row::Folder | Row::Place => items.push(plain(if s.favorite {
            Own::RemoveFromFavorites
        } else {
            Own::AddToFavorites
        })),
    }
    if s.row == Row::Place {
        items.extend([plain(Own::HideFromSidebar), plain(Own::SidebarSettings)]);
    }
    items.push(plain(Own::CopyPath));
    items
}

/// `items` without shortcuts beside them.
fn without_keys(items: Vec<OwnItem>) -> Vec<OwnItem> {
    items
        .into_iter()
        .map(|item| match item {
            OwnItem::Entry(entry) => OwnItem::Entry(shile_core::shell_menu::OwnEntry {
                keys: None,
                ..entry
            }),
            OwnItem::Submenu { label, items } => OwnItem::Submenu {
                label,
                items: without_keys(items),
            },
            OwnItem::Line => OwnItem::Line,
        })
        .collect()
}

/// What the sidebar calls on a right-click, while `view` is the side in use's folder view.
/// `on_rename` opens a favorite's rename field (the window holds it).
pub fn sidebar_menus(view: &Entity<ExplorerView>, on_rename: OnRename) -> OnMenu {
    let view = view.downgrade();
    Some(Rc::new(move |menu_for, extended, window, cx| {
        let on_rename = on_rename.clone();
        let done = view.update(cx, |view, cx| {
            view.sidebar_menu(menu_for, extended, on_rename, window, cx);
        });
        if done.is_err() {
            log::debug!("sidebar right-click after the view closed");
        }
    }))
}

impl ExplorerView {
    /// Shows the menu for a sidebar row.
    fn sidebar_menu(
        &mut self,
        menu_for: MenuFor,
        extended: bool,
        on_rename: OnRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let location = menu_for.location().clone();
        let row = Row::of(&menu_for);
        let shape = Shape {
            row,
            favorite: favorites::contains(&location, cx),
            terminal: !location.is_server(),
            restorable: favorites::can_restore_known(cx),
        };
        let own = own::to_items(&layout(&shape), &Snapshot::default(), cx);
        // Windows runs its entries from the folder the item is in (a drive or computer: itself).
        let folder = location.parent().unwrap_or_else(|| location.clone());
        let item = [location.path()];
        let request = windows_menu::request(
            &folder.path(),
            &item,
            extended,
            without_keys(own),
            None,
            window,
            cx,
        );
        let Some(mut request) = request else {
            return;
        };
        if row != Row::Folder {
            request
                .hidden
                .extend(NOT_FOR_PLACES.map(|verb| verb.to_owned()));
        }
        windows_menu::show(request, window, cx, move |view, closed, window, cx| {
            view.sidebar_menu_closed(&menu_for, closed, &on_rename, window, cx);
        });
    }

    fn sidebar_menu_closed(
        &mut self,
        menu_for: &MenuFor,
        closed: Result<Choice, MenuError>,
        on_rename: &OnRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match closed {
            Ok(Choice::Nothing | Choice::Windows(_)) => {}
            Ok(Choice::Own(id)) => match Own::from_id(id) {
                Some(own) => self.do_sidebar_own(own, menu_for, on_rename, window, cx),
                None => log::warn!("the sidebar's menu answered with an unknown entry {id}"),
            },
            Ok(Choice::Taken(verb)) => match TakenVerb::from_verb(&verb) {
                Some(taken) => self.do_sidebar_taken(taken, menu_for, window, cx),
                None => log::warn!("the sidebar's menu answered with an unknown verb {verb:?}"),
            },
            Err(e) => windows_menu::couldnt_show(&e, window, cx),
        }
    }

    /// One of Shile's own entries, for the row's folder.
    fn do_sidebar_own(
        &mut self,
        own: Own,
        menu_for: &MenuFor,
        on_rename: &OnRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let location = menu_for.location().clone();
        match own {
            Own::OpenInNewTab => cx.emit(ExplorerEvent::OpenInNewTab(Place::Folder(location))),
            Own::OpenOnOtherSide => {
                cx.emit(ExplorerEvent::OpenOnOtherSide(Place::Folder(location)));
            }
            Own::OpenInTerminal => open_terminal(location.path(), window, cx),
            Own::OpenInExplorer => open_explorer(location.path(), window, cx),
            Own::AddToFavorites | Own::RemoveFromFavorites => {
                set_favorite(&location, own == Own::AddToFavorites, cx);
            }
            Own::HideFromSidebar => {
                crate::sidebar::change_layout(cx, |layout| layout.hide_place(&location));
            }
            Own::RenameFavorite => match menu_for {
                // Only if that favorite is still where it was when the menu opened.
                MenuFor::Favorite(index, _) if favorites::is_at(*index, &location, cx) => {
                    on_rename(*index, window, cx);
                }
                _ => self.changed_meanwhile(window, cx),
            },
            Own::RestoreWindowsFolders => favorites::restore_known(cx),
            Own::SidebarSettings => window.dispatch_action(Section::open_settings(), cx),
            Own::CopyPath => copy_paths(&[location.path()], window, cx),
            _ => log::warn!("{own:?} chosen from the sidebar's menu"),
        }
    }

    /// One of Windows' entries that Shile carries out itself, for the row's folder.
    fn do_sidebar_taken(
        &mut self,
        taken: TakenVerb,
        menu_for: &MenuFor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let location = menu_for.location().clone();
        let path: PathBuf = location.path();
        match taken {
            TakenVerb::Open => self.navigate(location, window, cx),
            TakenVerb::Cut | TakenVerb::Copy => {
                clipboard::put_files(vec![path], taken == TakenVerb::Cut, window, cx);
            }
            TakenVerb::Paste => self.read_and_paste(path, window, cx),
            TakenVerb::NewFolder => self.navigate_then(location, Then::NewFolder, window, cx),
            // Left out of other rows' menus (`NOT_FOR_PLACES`); only a tree folder gets here.
            TakenVerb::Delete if Row::of(menu_for) == Row::Folder => {
                self.remove(Request::Recycle { items: vec![path] }, window, cx);
            }
            TakenVerb::Rename if Row::of(menu_for) == Row::Folder => match location.parent() {
                Some(above) => self.navigate_then(above, Then::Rename(path), window, cx),
                None => log::warn!("Rename chosen for a folder with nothing above it"),
            },
            TakenVerb::Delete | TakenVerb::Rename => {
                log::warn!("{taken:?} chosen from a menu it was left out of");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::Location;

    fn names(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Entry(own, _) => format!("{own:?}"),
                Item::Submenu(label, _) => format!("{label} >"),
                Item::Line => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn a_tree_folder_gets_the_folder_entries() {
        let s = Shape {
            row: Row::Folder,
            favorite: false,
            terminal: true,
            restorable: true,
        };
        assert_eq!(
            names(&layout(&s)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInTerminal",
                "OpenInExplorer",
                "AddToFavorites",
                "CopyPath"
            ]
        );
        let favorite = Shape {
            favorite: true,
            ..s
        };
        assert!(names(&layout(&favorite)).contains(&"RemoveFromFavorites".to_owned()));
    }

    #[test]
    fn drives_and_network_places_can_be_hidden() {
        let computer = Shape {
            row: Row::Place,
            favorite: false,
            terminal: false,
            restorable: false,
        };
        assert_eq!(
            names(&layout(&computer)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInExplorer",
                "AddToFavorites",
                "HideFromSidebar",
                "SidebarSettings",
                "CopyPath"
            ]
        );
    }

    #[test]
    fn a_favorite_is_renamed_or_removed_as_a_favorite() {
        let s = Shape {
            row: Row::Favorite,
            favorite: true,
            terminal: true,
            restorable: false,
        };
        assert_eq!(
            names(&layout(&s)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInTerminal",
                "OpenInExplorer",
                "RenameFavorite",
                "RemoveFromFavorites",
                "CopyPath"
            ]
        );
        // Restore shows only while one of Windows' folders is missing.
        let restorable = Shape {
            restorable: true,
            ..s
        };
        assert!(names(&layout(&restorable)).contains(&"RestoreWindowsFolders".to_owned()));
    }

    #[test]
    fn sidebar_entries_have_no_shortcuts() {
        let entry = shile_core::shell_menu::OwnEntry::new(5, "Copy path")
            .keys(Some("Ctrl+Shift+C".to_owned()));
        let items = vec![
            OwnItem::Entry(entry.clone()),
            OwnItem::Submenu {
                label: "More".to_owned(),
                items: vec![OwnItem::Entry(entry)],
            },
        ];
        let bare = without_keys(items);
        let OwnItem::Entry(top) = &bare[0] else {
            panic!("an entry")
        };
        assert_eq!(top.keys, None);
        let OwnItem::Submenu { items, .. } = &bare[1] else {
            panic!("a submenu")
        };
        assert!(matches!(&items[0], OwnItem::Entry(inner) if inner.keys.is_none()));
    }

    #[test]
    fn the_folders_location_is_what_the_menu_acts_on() {
        let docs = Location::parse(r"C:\sandbox\docs", None).expect("a path");
        assert_eq!(MenuFor::Favorite(2, docs.clone()).location(), &docs);
        assert_eq!(Row::of(&MenuFor::Place(docs.clone())), Row::Place);
        assert_eq!(Row::of(&MenuFor::Folder(docs)), Row::Folder);
    }
}
