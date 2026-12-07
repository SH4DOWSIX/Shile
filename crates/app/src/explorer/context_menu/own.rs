//! Shile's own entries at the top of the right-click menu: which a menu gets, in what order,
//! ticked or dotted as things stand, and their wording.
//!
//! On one folder: Open in new tab, Open on the other side, Open in Terminal, Open in File Explorer, Add to / Remove from
//! favorites. On the list's empty space, as Explorer has: View ▸ (row density, shading, what
//! shows), Sort by ▸ (the keys, then the direction), Refresh, Undo / Redo (when there's something
//! to undo or redo), then a line, Open in Terminal, Open in File Explorer and the favorite entry for the folder shown.
//! On items in a folder (not a network computer's shares): Move to new folder, Compress…, and Tag ▸
//! (the colour tags, ticked if every item has them), Add to tray. On one search
//! result: Open file location, first. Copy path always comes last. Open in Terminal is left out for a network computer (its list of
//! shares isn't a folder a terminal can start in).
//!
//! [`layout`] decides the entries from a [`Snapshot`] of how things stand (tested here);
//! [`to_items`] words them for the helper. The sidebar's menu ([`super::sidebar`]) uses the same
//! entries, plus its own few (Hide from sidebar, the favorite's Rename and Restore, and Sidebar
//! settings), laid out there.

use shile_core::file_ops::Kind;
use shile_core::row_density::RowDensity;
use shile_core::shell_menu::{Mark, OwnEntry, OwnItem};
use shile_core::sort::{SortKey, SortOrder};
use shile_core::tags::{Tag, TagSet};

use super::super::sort_menu;
use crate::strings::context_menu as text;
use crate::strings::replace_explorer::OPEN_IN_EXPLORER;
use crate::strings::tags as tag_text;
use crate::strings::tray as tray_text;
use crate::{keymap, shortcut_list, strings};

/// Shile's own entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Own {
    OpenLocation,
    OpenInNewTab,
    OpenOnOtherSide,
    OpenInTerminal,
    OpenInExplorer,
    AddToFavorites,
    RemoveFromFavorites,
    MoveToNewFolder,
    Compress,
    Tag(Tag),
    ClearTags,
    Tray,
    CopyPath,
    HideFromSidebar,
    RenameFavorite,
    RestoreWindowsFolders,
    SidebarSettings,
    Refresh,
    Undo,
    Redo,
    SortBy(SortKey),
    SortAscending,
    SortDescending,
    Density(RowDensity),
    ToggleShading,
    ToggleHidden,
    ToggleProtected,
    ToggleExtensions,
}

impl Own {
    /// Every entry, for looking one up by its id.
    fn all() -> impl Iterator<Item = Self> {
        [
            Self::OpenLocation,
            Self::OpenInNewTab,
            Self::OpenOnOtherSide,
            Self::OpenInTerminal,
            Self::OpenInExplorer,
            Self::AddToFavorites,
            Self::RemoveFromFavorites,
            Self::MoveToNewFolder,
            Self::Compress,
            Self::ClearTags,
            Self::Tray,
            Self::CopyPath,
            Self::HideFromSidebar,
            Self::RenameFavorite,
            Self::RestoreWindowsFolders,
            Self::SidebarSettings,
            Self::Refresh,
            Self::Undo,
            Self::Redo,
            Self::SortAscending,
            Self::SortDescending,
            Self::ToggleShading,
            Self::ToggleHidden,
            Self::ToggleProtected,
            Self::ToggleExtensions,
        ]
        .into_iter()
        .chain(SortKey::ALL.map(Self::SortBy))
        .chain(Tag::ALL.map(Self::Tag))
        .chain(RowDensity::ALL.map(Self::Density))
    }

    /// Its id in the menu (each entry's own, so a choice comes back as the entry).
    pub(super) fn id(self) -> u32 {
        match self {
            Self::OpenInNewTab => 1,
            Self::OpenOnOtherSide => 2,
            Self::AddToFavorites => 3,
            Self::RemoveFromFavorites => 4,
            Self::CopyPath => 5,
            Self::Refresh => 6,
            Self::Undo => 7,
            Self::Redo => 8,
            Self::OpenInTerminal => 9,
            Self::MoveToNewFolder => 10,
            Self::HideFromSidebar => 11,
            Self::RenameFavorite => 12,
            Self::RestoreWindowsFolders => 13,
            Self::SidebarSettings => 14,
            Self::OpenLocation => 15,
            Self::Compress => 16,
            Self::ClearTags => 17,
            Self::Tray => 18,
            Self::OpenInExplorer => 19,
            Self::Tag(tag) => 20 + tag as u32,
            Self::SortBy(key) => 100 + key as u32,
            Self::SortAscending => 120,
            Self::SortDescending => 121,
            Self::Density(density) => 200 + density as u32,
            Self::ToggleShading => 210,
            Self::ToggleHidden => 211,
            Self::ToggleProtected => 212,
            Self::ToggleExtensions => 213,
        }
    }

    pub(super) fn from_id(id: u32) -> Option<Self> {
        Self::all().find(|own| own.id() == id)
    }
}

/// The colour tags on the items a menu is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TagsShown {
    /// Those every item has (ticked).
    pub on_all: TagSet,
    /// Whether any item has any (to take off).
    pub any: bool,
}

/// How things stand when the menu opens: what its entries say and which are ticked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Snapshot {
    /// For one folder (the item, or the folder shown): whether it's a favorite.
    pub favorite: Option<bool>,
    /// That folder can have a terminal opened in it (it isn't a network computer).
    pub terminal: bool,
    /// The menu is for the list's empty space.
    pub empty_space: bool,
    /// The items can be moved into a new folder here (the folder shown isn't a network
    /// computer's list of shares).
    pub movable: bool,
    /// No folder shows (a tag's items do), so none can be made for them.
    pub no_folder: bool,
    /// The items' colour tags, if they can be tagged.
    pub tags: Option<TagsShown>,
    /// Whether the items are all in the tray (Add to tray, or Take out of it).
    pub in_tray: bool,
    /// The menu is for one search result (it can show the folder the item is in).
    pub result: bool,
    /// The list's order.
    pub order: SortOrder,
    pub density: RowDensity,
    pub shaded: bool,
    pub hidden: bool,
    pub protected: bool,
    pub extensions: bool,
    /// What Ctrl+Z and Ctrl+Y would undo and redo.
    pub undo: Option<Kind>,
    pub redo: Option<Kind>,
}

/// One item of Shile's part of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Entry(Own, Mark),
    Submenu(&'static str, Vec<Item>),
    Line,
}

pub(super) fn plain(own: Own) -> Item {
    Item::Entry(own, Mark::None)
}

fn tick(own: Own, on: bool) -> Item {
    Item::Entry(own, if on { Mark::Tick } else { Mark::None })
}

fn dot(own: Own, on: bool) -> Item {
    Item::Entry(own, if on { Mark::Dot } else { Mark::None })
}

/// Shile's entries for a menu, as things stand.
pub(super) fn layout(s: &Snapshot) -> Vec<Item> {
    let mut items = Vec::new();
    if s.result && !s.empty_space {
        items.push(plain(Own::OpenLocation));
    }
    if s.empty_space {
        let mut view: Vec<Item> = RowDensity::ALL
            .map(|density| dot(Own::Density(density), s.density == density))
            .into();
        view.extend([
            tick(Own::ToggleShading, s.shaded),
            Item::Line,
            tick(Own::ToggleHidden, s.hidden),
            tick(Own::ToggleProtected, s.protected),
            tick(Own::ToggleExtensions, s.extensions),
        ]);
        let mut sort: Vec<Item> = SortKey::ALL
            .map(|key| dot(Own::SortBy(key), s.order.key == key))
            .into();
        sort.extend([
            Item::Line,
            dot(Own::SortAscending, !s.order.descending),
            dot(Own::SortDescending, s.order.descending),
        ]);
        items.extend([
            Item::Submenu(text::VIEW, view),
            Item::Submenu(text::SORT_BY, sort),
            plain(Own::Refresh),
        ]);
        if s.undo.is_some() {
            items.push(plain(Own::Undo));
        }
        if s.redo.is_some() {
            items.push(plain(Own::Redo));
        }
        items.push(Item::Line);
    }
    if let Some(favorite) = s.favorite {
        if !s.empty_space {
            items.extend([plain(Own::OpenInNewTab), plain(Own::OpenOnOtherSide)]);
        }
        if s.terminal {
            items.push(plain(Own::OpenInTerminal));
        }
        items.push(plain(Own::OpenInExplorer));
        items.push(plain(if favorite {
            Own::RemoveFromFavorites
        } else {
            Own::AddToFavorites
        }));
    }
    if s.movable && !s.empty_space {
        if !s.no_folder {
            items.push(plain(Own::MoveToNewFolder));
        }
        items.push(plain(Own::Compress));
    }
    if let Some(tags) = s.tags.filter(|_| !s.empty_space) {
        let mut rows: Vec<Item> = Tag::ALL
            .map(|tag| tick(Own::Tag(tag), tags.on_all.contains(tag)))
            .into();
        if tags.any {
            rows.extend([Item::Line, plain(Own::ClearTags)]);
        }
        items.push(Item::Submenu(tag_text::TAG, rows));
        // What can be tagged can be gathered.
        items.push(plain(Own::Tray));
    }
    items.push(plain(Own::CopyPath));
    items
}

/// The items as the helper shows them: worded, with their shortcuts.
pub(super) fn to_items(items: &[Item], s: &Snapshot, cx: &gpui::App) -> Vec<OwnItem> {
    items
        .iter()
        .map(|item| match item {
            Item::Entry(own, mark) => {
                let entry = OwnEntry::new(own.id(), label(*own, s)).keys(keys(*own, cx));
                OwnItem::Entry(OwnEntry {
                    mark: *mark,
                    ..entry
                })
            }
            Item::Submenu(label, items) => OwnItem::Submenu {
                label: (*label).to_owned(),
                items: to_items(items, s, cx),
            },
            Item::Line => OwnItem::Line,
        })
        .collect()
}

/// What an entry says.
fn label(own: Own, s: &Snapshot) -> String {
    let fixed = match own {
        Own::OpenLocation => text::OPEN_LOCATION,
        Own::OpenInNewTab => text::OPEN_IN_NEW_TAB,
        Own::OpenOnOtherSide => text::OPEN_ON_OTHER_SIDE,
        Own::OpenInTerminal => text::OPEN_IN_TERMINAL,
        Own::OpenInExplorer => OPEN_IN_EXPLORER,
        Own::AddToFavorites => text::ADD_TO_FAVORITES,
        Own::RemoveFromFavorites => text::REMOVE_FROM_FAVORITES,
        Own::CopyPath => text::COPY_PATH,
        Own::MoveToNewFolder => text::MOVE_TO_NEW_FOLDER,
        Own::Compress => text::COMPRESS,
        Own::Tag(tag) => tag_text::name(tag),
        Own::ClearTags => tag_text::CLEAR,
        Own::Tray if s.in_tray => tray_text::TAKE_OUT,
        Own::Tray => tray_text::ADD,
        Own::HideFromSidebar => text::HIDE_FROM_SIDEBAR,
        Own::RenameFavorite => text::RENAME_FAVORITE,
        Own::RestoreWindowsFolders => strings::FAVORITE_MENU_RESTORE,
        Own::SidebarSettings => strings::SIDEBAR_MENU_SETTINGS,
        Own::Refresh => text::REFRESH,
        Own::Undo => return text::step(true, s.undo),
        Own::Redo => return text::step(false, s.redo),
        Own::SortBy(key) => sort_menu::key_label(key),
        Own::SortAscending => strings::SORT_ASCENDING,
        Own::SortDescending => strings::SORT_DESCENDING,
        Own::Density(density) => density.label(),
        Own::ToggleShading => strings::SHADE_ALTERNATE_ROWS,
        Own::ToggleHidden => strings::SHOW_HIDDEN,
        Own::ToggleProtected => strings::SHOW_PROTECTED,
        Own::ToggleExtensions => strings::SHOW_EXTENSIONS,
    };
    fixed.to_owned()
}

/// The shortcut that does the same as an entry, if there is one.
fn keys(own: Own, cx: &gpui::App) -> Option<String> {
    let action: Box<dyn gpui::Action> = match own {
        Own::CopyPath => Box::new(keymap::CopyPath),
        Own::Compress => Box::new(keymap::CompressSelected),
        Own::Tag(tag) => Box::new(keymap::ToggleTag(tag)),
        Own::ClearTags => Box::new(keymap::ClearTags),
        Own::Tray => Box::new(keymap::ToggleInTray),
        Own::Refresh => Box::new(keymap::Refresh),
        Own::Undo => Box::new(keymap::Undo),
        Own::Redo => Box::new(keymap::Redo),
        Own::SortBy(key) => Box::new(keymap::SortBy(key)),
        Own::ToggleShading => Box::new(keymap::ToggleRowShading),
        Own::ToggleHidden => Box::new(keymap::ToggleHidden),
        Own::ToggleProtected => Box::new(keymap::ToggleProtected),
        Own::ToggleExtensions => Box::new(keymap::ToggleExtensions),
        _ => return None,
    };
    shortcut_list::hint(action.as_ref(), cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Own::*;

    /// The top-level entries, without the submenus' contents.
    fn top(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Entry(own, _) => format!("{own:?}"),
                Item::Submenu(label, _) => format!("{label} >"),
                Item::Line => "-".to_owned(),
            })
            .collect()
    }

    fn submenu<'a>(items: &'a [Item], wanted: &str) -> &'a [Item] {
        items
            .iter()
            .find_map(|item| match item {
                Item::Submenu(label, items) if *label == wanted => Some(items.as_slice()),
                _ => None,
            })
            .expect("the submenu")
    }

    fn marked(items: &[Item]) -> Vec<Own> {
        items
            .iter()
            .filter_map(|item| match item {
                Item::Entry(own, mark) if *mark != Mark::None => Some(*own),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn items_get_their_folder_entries() {
        let folder = Snapshot {
            favorite: Some(false),
            terminal: true,
            ..Snapshot::default()
        };
        assert_eq!(
            top(&layout(&folder)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInTerminal",
                "OpenInExplorer",
                "AddToFavorites",
                "CopyPath"
            ]
        );
        // A network computer (its shares) is no place for a terminal.
        let computer = Snapshot {
            terminal: false,
            ..folder
        };
        assert_eq!(
            top(&layout(&computer)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInExplorer",
                "AddToFavorites",
                "CopyPath"
            ]
        );
        let favorite = Snapshot {
            favorite: Some(true),
            ..computer
        };
        assert_eq!(
            top(&layout(&favorite)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInExplorer",
                "RemoveFromFavorites",
                "CopyPath"
            ]
        );
        // A file, or several items.
        assert_eq!(top(&layout(&Snapshot::default())), ["CopyPath"]);
        // Items in a folder can be moved into a new one (not a computer's shares).
        let movable = Snapshot {
            movable: true,
            ..Snapshot::default()
        };
        assert_eq!(
            top(&layout(&movable)),
            ["MoveToNewFolder", "Compress", "CopyPath"]
        );
        let folder = Snapshot {
            movable: true,
            ..folder
        };
        assert_eq!(
            top(&layout(&folder)),
            [
                "OpenInNewTab",
                "OpenOnOtherSide",
                "OpenInTerminal",
                "OpenInExplorer",
                "AddToFavorites",
                "MoveToNewFolder",
                "Compress",
                "CopyPath"
            ]
        );
    }

    #[test]
    fn one_search_result_can_show_its_folder_first() {
        let result = Snapshot {
            result: true,
            movable: true,
            ..Snapshot::default()
        };
        assert_eq!(
            top(&layout(&result)),
            ["OpenLocation", "MoveToNewFolder", "Compress", "CopyPath"]
        );
        // Never on the empty space.
        let space = Snapshot {
            empty_space: true,
            ..result
        };
        assert!(!top(&layout(&space)).contains(&"OpenLocation".to_owned()));
        assert_eq!(
            Own::from_id(Own::OpenLocation.id()),
            Some(Own::OpenLocation)
        );
    }

    #[test]
    fn items_can_be_tagged_and_show_the_tags_they_all_have() {
        use shile_core::tags::Tag as T;
        let mut s = Snapshot {
            movable: true,
            no_folder: true,
            tags: Some(TagsShown {
                on_all: TagSet::default().with(T::Green, true),
                any: true,
            }),
            ..Snapshot::default()
        };
        let items = layout(&s);
        // In a tag's list there's no folder to make another in.
        assert_eq!(top(&items), ["Compress", "Tag >", "Tray", "CopyPath"]);
        let rows = submenu(&items, tag_text::TAG);
        assert_eq!(marked(rows), [Own::Tag(T::Green)]);
        assert_eq!(rows.last(), Some(&plain(ClearTags)));
        // Nothing to take off.
        s.tags = Some(TagsShown {
            on_all: TagSet::default(),
            any: false,
        });
        assert_eq!(submenu(&layout(&s), tag_text::TAG).len(), T::ALL.len());
        // Never on the empty space.
        s.empty_space = true;
        assert!(!top(&layout(&s)).contains(&"Tag >".to_owned()));
    }

    #[test]
    fn the_empty_space_gets_view_sort_refresh_and_undo_as_explorer() {
        let mut s = Snapshot {
            favorite: Some(false),
            terminal: true,
            empty_space: true,
            movable: true,
            ..Snapshot::default()
        };
        assert_eq!(
            top(&layout(&s)),
            [
                "View >",
                "Sort by >",
                "Refresh",
                "-",
                "OpenInTerminal",
                "OpenInExplorer",
                "AddToFavorites",
                "CopyPath"
            ]
        );
        s.undo = Some(Kind::Rename);
        s.redo = Some(Kind::Copy);
        assert_eq!(
            top(&layout(&s)),
            [
                "View >",
                "Sort by >",
                "Refresh",
                "Undo",
                "Redo",
                "-",
                "OpenInTerminal",
                "OpenInExplorer",
                "AddToFavorites",
                "CopyPath"
            ]
        );
    }

    #[test]
    fn ticks_and_dots_follow_how_things_stand() {
        let s = Snapshot {
            favorite: Some(true),
            empty_space: true,
            order: SortOrder::default()
                .chosen(SortKey::Size)
                .with_descending(true),
            density: RowDensity::Compact,
            hidden: true,
            extensions: true,
            ..Snapshot::default()
        };
        let items = layout(&s);
        assert_eq!(
            marked(submenu(&items, text::SORT_BY)),
            [SortBy(SortKey::Size), SortDescending]
        );
        assert_eq!(
            marked(submenu(&items, text::VIEW)),
            [Density(RowDensity::Compact), ToggleHidden, ToggleExtensions]
        );
        // Every key and density is offered.
        assert_eq!(submenu(&items, text::SORT_BY).len(), SortKey::ALL.len() + 3);
    }

    #[test]
    fn entries_come_back_by_their_ids() {
        let all: Vec<Own> = Own::all().collect();
        for own in &all {
            assert_eq!(Own::from_id(own.id()), Some(*own));
        }
        let mut ids: Vec<u32> = all.iter().map(|own| own.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "two entries share an id");
        assert_eq!(Own::from_id(0), None);
    }

    #[test]
    fn undo_says_what_it_undoes() {
        let s = Snapshot {
            undo: Some(Kind::Rename),
            redo: Some(Kind::NewFolder),
            ..Snapshot::default()
        };
        assert_eq!(label(Undo, &s), "Undo rename");
        assert_eq!(label(Redo, &s), "Redo new folder");
    }
}
