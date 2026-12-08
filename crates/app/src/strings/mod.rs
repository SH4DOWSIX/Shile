//! Every piece of text the app shows the user, in one place (CLAUDE.md, "Shared things live in one
//! place"), so wording stays consistent and is easy to change.
//!
//! - [`archives`]: zip, 7z and tar files opened like folders.
//! - [`batch_rename`]: the card that renames several items.
//! - [`checking`]: checking copies against their originals.
//! - [`clipboard`]: copy, cut, paste and Copy path.
//! - [`context_menu`]: the file list's right-click menu.
//! - [`drives`]: ejecting drives.
//! - [`drag_drop`]: the captions under dragged files, and drop notices.
//! - [`file_ops`]: renaming, undo and redo, and why an item couldn't be changed.
//! - [`jump_list`]: the menu of Shile's taskbar button.
//! - [`network`]: network drives that aren't connected, and signing in to shared folders.
//! - [`operations`]: the operations panel (copies and moves in progress).
//! - [`palette`]: the command palette's text and each command's name.
//! - [`preview`]: what the preview pane says about a file's contents.
//! - [`recycle_bin`]: the Recycle Bin view and its sidebar button.
//! - [`search`]: the search box's reach, search results and their status.
//! - `settings_page`: the settings page (its names are used as `strings::SETTING…`).
//! - [`shortcuts`]: the list of keyboard shortcuts (settings page).
//! - [`tags`]: colour tags.
//! - [`tray`]: the collection tray.
//! - [`updates`]: Shile's version, and newer ones.
//! - [`workspaces`]: the workspace menu, settings category and commands.

pub mod action_buttons;
pub mod archives;
pub mod background;
pub mod batch_rename;
pub mod checking;
pub mod clashes;
pub mod clipboard;
pub mod cloud;
pub mod compare;
pub mod compress;
pub mod context_menu;
pub mod drag_drop;
pub mod drives;
pub mod file_ops;
pub mod jump_list;
pub mod network;
pub mod operations;
pub mod palette;
pub mod preview;
pub mod properties;
pub mod quick_look;
pub mod recycle_bin;
pub mod replace_explorer;
pub mod search;
mod settings_page;
pub mod shortcuts;
pub mod start_with_windows;
pub mod tags;
pub mod tray;
pub mod updates;
pub mod workspaces;

pub use settings_page::*;

// ─── Tabs (see `crate::pane`)
/// Tooltip of the `+` button.
pub const NEW_TAB: &str = "New tab";
/// Tooltip of a tab's ✕.
pub const CLOSE_TAB: &str = "Close tab";
/// A pinned tab's tooltip: its folder (or page), then this.
pub fn pinned_tooltip(what: &str) -> String {
    format!("{what} (pinned)")
}

// Tab right-click menu (see `crate::pane::tab_menu`).
pub const TAB_MENU_DUPLICATE: &str = "Duplicate tab";
pub const TAB_MENU_PIN: &str = "Pin tab";
pub const TAB_MENU_UNPIN: &str = "Unpin tab";
pub const TAB_MENU_CLOSE: &str = "Close tab";
pub const TAB_MENU_CLOSE_OTHERS: &str = "Close other tabs";
pub const TAB_MENU_CLOSE_RIGHT: &str = "Close tabs to the right";
pub const TAB_MENU_REOPEN: &str = "Reopen closed tab";

/// The window's title on the taskbar: the active tab's title, then the app's name.
pub fn window_title(shown: &str) -> String {
    format!("{shown} - {APP_NAME}")
}

/// What a place is called (its tab, breadcrumb, Back / Forward menus): a folder's name, "Home" or
/// "Recycle Bin".
pub fn place_name(place: &shile_core::Place) -> String {
    match place {
        shile_core::Place::Home => HOME_TITLE.to_owned(),
        shile_core::Place::RecycleBin => recycle_bin::TITLE.to_owned(),
        shile_core::Place::Tagged(tag) => tags::place(tags::name(*tag)),
        shile_core::Place::Folder(location) => location.name(),
    }
}

// ─── Home page (see `crate::explorer::home_page`)
/// The Home page's name: its tab, breadcrumb and sidebar row.
pub const HOME_TITLE: &str = "Home";
/// Tooltip of the sidebar's Home row.
pub const TOOLTIP_HOME: &str = "Favorites, drives and recent files";
/// The Home page's list of recent files (its other sections share the sidebar's names).
pub const HOME_RECENT: &str = "Recent files";
/// Under "Recent files" before Windows' list has been read.
pub const HOME_RECENT_LOOKING: &str = "Looking for recent files\u{2026}";
/// Under "Recent files" when Windows' list has none.
pub const HOME_RECENT_NONE: &str = "Files you open will show here.";
/// Under "Recent files" when Windows' own switch for its Recent list is off.
pub const HOME_RECENT_WINDOWS_OFF: &str = "Windows isn't keeping a list of recent files. To \
    turn it on: Windows Settings \u{203a} Personalization \u{203a} Start \u{203a} Show recently \
    opened items.";
/// Under "Favorites" when there are none.
pub fn home_favorites_none(key: Option<&str>) -> String {
    match key {
        Some(key) => format!("No favorites yet. Press {key} in a folder to add it."),
        None => "No favorites yet. Drag folders to Favorites in the sidebar.".to_owned(),
    }
}
/// Tooltip of a recent file's button that opens its folder.
pub const TOOLTIP_SHOW_IN_FOLDER: &str = "Show in its folder";
/// Status bar on the Home page.
pub fn recent_count(count: &str, n: usize) -> String {
    if n == 1 {
        format!("{count} recent file")
    } else {
        format!("{count} recent files")
    }
}

// ─── Settings page (see `crate::settings_page`)
/// The settings tab's title, and the window title while it's shown.
pub const SETTINGS_TITLE: &str = "Settings";
/// Tooltip of the title bar's settings button.
pub const OPEN_SETTINGS: &str = "Settings";

// ─── Split view

/// The split button's label: one side.
pub const SPLIT_ONE: &str = "One side";
/// The split button's label: two sides next to each other.
pub const SPLIT_LEFT_RIGHT: &str = "Left | Right";
/// The split button's label: one side above the other.
pub const SPLIT_TOP_BOTTOM: &str = "Top / Bottom";
/// The split button's tooltip.
pub fn split_tooltip(split: Option<&str>, switch: Option<&str>) -> String {
    let mut text = "Split view: click to change".to_owned();
    if let Some(key) = split {
        text.push_str(&format!(". {key} splits or unsplits"));
    }
    if let Some(key) = switch {
        text.push_str(if split.is_some() { ", " } else { ". " });
        text.push_str(&format!("{key} moves to the other side"));
    }
    text
}
/// Tooltip of the sidebar's and the preview pane's edge.
pub const PANE_EDGE_TOOLTIP: &str = "Drag to resize, double-click for the usual width";
/// The divider's tooltip.
pub const DIVIDER_TOOLTIP: &str = "Drag to resize, double-click to make both sides equal";

// ─── Settings file problems (see `crate::settings`)
/// Title of the notice shown when the settings file couldn't be used.
pub const SETTINGS_PROBLEM_TITLE: &str = "Settings were reset";

/// The settings file was broken and has been kept as a backup.
pub fn settings_corrupt_backed_up(backup: &str) -> String {
    format!(
        "Your settings file was damaged, so Shile started with default settings. \
         The damaged file was kept as {backup}."
    )
}

/// The settings file was broken and couldn't be moved aside.
pub const SETTINGS_CORRUPT_NOT_BACKED_UP: &str = "Your settings file was damaged, so Shile \
    started with default settings. It couldn't be backed up, so Shile won't save settings \
    this session and the file is left as it is.";

/// The settings file couldn't be read at all.
pub fn settings_unreadable(reason: &str) -> String {
    format!(
        "Shile couldn't read your settings file ({reason}), so it started with default \
         settings. The file is left as it is and settings won't be saved this session."
    )
}

/// Windows didn't say where to keep app data.
pub const SETTINGS_NO_FOLDER: &str = "Windows didn't say where app data is kept (%APPDATA% is \
    not set), so Shile started with default settings and won't save changes this session.";

/// A change couldn't be saved.
pub fn settings_not_saved(reason: &str) -> String {
    format!(
        "Shile couldn't save your settings ({reason}). Your changes apply now but may be lost \
         when Shile closes."
    )
}

// ─── Window and title bar (see `crate::shell`)
/// The app's name: window title and the mark in the title bar.
pub const APP_NAME: &str = "Shile";

// ─── Explorer view (see `crate::explorer`)
/// Column headers (also the sort menu's keys): name, date modified, type, size, and the ones
/// hidden at first: date created, extension, attributes.
pub const COLUMN_NAME: &str = "Name";
/// Column header.
pub const COLUMN_MODIFIED: &str = "Date modified";
/// Column header.
pub const COLUMN_TYPE: &str = "Type";
/// Column header.
pub const COLUMN_SIZE: &str = "Size";
/// Column header.
pub const COLUMN_CREATED: &str = "Date created";
/// Column header.
pub const COLUMN_EXTENSION: &str = "Extension";
/// Column header.
pub const COLUMN_ATTRIBUTES: &str = "Attributes";
/// Search results' column saying where each item is.
pub const COLUMN_FOLDER: &str = "Folder";
// The column headings' right-click menu: which columns show, then the folder's view.
pub const VIEW_MENU_COLUMNS: &str = "Columns";
pub const VIEW_MENU_USE_EVERYWHERE: &str = "Use this view for every folder";
pub const VIEW_MENU_RESET: &str = "Reset this folder's view";

/// Type column for a folder.
pub const TYPE_FOLDER: &str = "Folder";
/// What a computer on the network is, in the preview pane.
pub const TYPE_COMPUTER: &str = "Computer on the network";
/// Type column for a link to a folder (junction, folder symlink).
pub const TYPE_FOLDER_LINK: &str = "Folder link";
/// Type column for a link to a file.
pub const TYPE_LINK: &str = "Link";
/// Type column for a Windows shortcut (`.lnk`).
pub const TYPE_SHORTCUT: &str = "Shortcut";
/// Type column for a file without an extension.
pub const TYPE_FILE: &str = "File";
/// Type column for a file with an extension, e.g. "PDF file".
pub fn type_file_with_extension(extension: &str) -> String {
    format!("{} file", extension.to_uppercase())
}

/// Tooltips of the navigation buttons.
pub const TOOLTIP_BACK: &str = "Back";
/// Tooltip.
pub const TOOLTIP_FORWARD: &str = "Forward";
/// Tooltip.
pub const TOOLTIP_UP: &str = "Up to the parent folder";
/// Tooltip of the path field.
pub const TOOLTIP_EDIT_PATH: &str = "Click to type a path";
/// Title of the notice when a typed path can't be used.
pub const PATH_PROBLEM_TITLE: &str = "Can't go there";

/// Status bar: how many items (with "item" or "items").
pub fn item_count(count: &str, n: usize) -> String {
    if n == 1 {
        format!("{count} item")
    } else {
        format!("{count} items")
    }
}
/// Status bar: how many are selected.
pub fn selected_count(count: &str) -> String {
    format!("{count} selected")
}
/// Status bar while a folder is still being read.
pub fn loading_count(count: &str) -> String {
    format!("Loading… {count} so far")
}
/// Status bar before anything has arrived (also the breadcrumb's folder lists).
pub const LOADING: &str = "Loading…";
/// A breadcrumb separator's folder list when the folder has no folders inside (that show).
pub const CRUMB_MENU_EMPTY: &str = "No folders inside";
/// A breadcrumb separator's folder list when the folder couldn't be read.
pub fn crumb_menu_failed(reason: &str) -> String {
    format!("Can't open: {reason}")
}

/// The list when the folder couldn't be read at all. `retry` adds how to try again (for
/// connection problems, which may pass); `key` is Refresh's, if it has one.
pub fn folder_failed(reason: &str, retry: bool, key: Option<&str>) -> String {
    match key {
        Some(key) if retry => {
            format!("Shile can't open this folder: {reason}. Press {key} to try again.")
        }
        None if retry => {
            format!("Shile can't open this folder: {reason}. Open it again to try once more.")
        }
        _ => format!("Shile can't open this folder: {reason}."),
    }
}
/// The list while a network folder is slow to answer: where, and for how long so far.
pub fn connecting_to(place: &str, seconds: u64) -> String {
    format!("Connecting to {place}… {seconds} s")
}
/// The list while a local drive is slow to answer (a sleeping disk spinning up, say).
pub fn waiting_for_drive(place: &str, seconds: u64) -> String {
    format!("Waiting for {place} to answer… {seconds} s")
}
/// Status bar while a network folder is slow to answer.
pub fn connecting(seconds: u64) -> String {
    format!("Connecting… {seconds} s")
}
/// Status bar while a local drive is slow to answer.
pub fn waiting(seconds: u64) -> String {
    format!("Waiting for the drive… {seconds} s")
}
/// The status bar when only part of the folder could be read.
pub fn folder_partial(reason: &str) -> String {
    format!("Only part of this folder could be read: {reason}.")
}
/// Title of the notice when a file couldn't be opened.
pub const OPEN_FAILED_TITLE: &str = "Couldn't open";
/// The notice text: which file, and Windows' reason.
pub fn open_failed(name: &str, reason: &str) -> String {
    format!("{name}: {reason}.")
}
/// Why a folder whose name isn't valid Unicode (shown with a "�") can't be opened.
pub const NAME_NOT_READABLE: &str = "its name has characters Windows stores in a form Shile can't show, so Shile won't guess which folder it is";
/// The list when the folder has nothing in it.
pub const FOLDER_EMPTY: &str = "This folder is empty.";
/// The list when a computer on the network (`\\name`) shares no folders.
pub const COMPUTER_NO_SHARES: &str = "This computer doesn't share any folders.";

/// The list when every item in the folder is hidden.
pub fn all_items_hidden(hidden: &str) -> String {
    format!("Nothing to show: this folder only has hidden items ({hidden}).")
}
/// Status bar: how many items the view-options switches leave out.
pub fn hidden_count(count: &str) -> String {
    format!("{count} hidden")
}
/// Tooltip of the toolbar's sort button.
pub const TOOLTIP_SORT: &str = "Sort";
/// Headings of the sort button's menu: the keys, then the direction.
pub const SORT_MENU_BY: &str = "Sort by";
pub const SORT_MENU_ORDER: &str = "Order";
/// Sort menu: smallest / oldest / A first.
pub const SORT_ASCENDING: &str = "Ascending";
/// Sort menu: largest / newest / Z first.
pub const SORT_DESCENDING: &str = "Descending";
/// Tooltip of the toolbar's View button.
pub const TOOLTIP_VIEW_OPTIONS: &str = "View";
/// The View menu's first heading: details or icons (Phase 4 task 2).
pub const VIEW_MENU_LAYOUT: &str = "Layout";
/// The layouts, in the View menu's switch.
pub const LAYOUT_DETAILS: &str = "Details";
pub const LAYOUT_ICONS: &str = "Icons";
pub const LAYOUT_COLUMNS: &str = "Columns";
/// A side column of the column view while its folder is first read.
pub const COLUMN_READING: &str = "Reading…";
/// A side column of the column view showing an empty folder (or one whose items are all hidden).
pub const COLUMN_EMPTY: &str = "Nothing here";
/// A side column of the column view whose folder couldn't be read.
pub const COLUMN_FAILED: &str = "Couldn't read this folder";
/// The View menu's heading over the icons view's sizes; the status bar slider's name.
pub const VIEW_MENU_PICTURE_SIZE: &str = "Picture size";
/// The View menu's heading over the groupings (details layout, Phase 4 task 8).
pub const VIEW_MENU_GROUP_BY: &str = "Group by";
/// The View menu's heading for row density and shading (details layout).
pub const VIEW_MENU_ROWS: &str = "Rows";
/// View menu and settings: shade every other row.
pub const SHADE_ALTERNATE_ROWS: &str = "Shade alternate rows";
/// View menu and settings: folders open in place in the details list (Phase 4 task 9).
pub const EXPAND_FOLDERS_IN_LIST: &str = "Expand folders in the list";
/// The View menu's second heading: the show switches.
pub const VIEW_OPTIONS_HEADING: &str = "Show";
/// View-options menu: hidden items.
pub const SHOW_HIDDEN: &str = "Hidden items";
/// View-options menu: protected operating-system files.
pub const SHOW_PROTECTED: &str = "Protected system files";
/// View-options menu: file name extensions.
pub const SHOW_EXTENSIONS: &str = "File name extensions";

/// Grey hint text in the empty filter box.
pub const FILTER_PLACEHOLDER: &str = "Filter this folder";
/// The compact filter button's tooltip (side-by-side split): what it does, or what it filters by.
pub fn compact_filter_tooltip(text: &str, key: Option<&str>) -> String {
    match key {
        _ if text.is_empty() => action_buttons::tooltip(FILTER_PLACEHOLDER, key),
        Some(key) => format!("Filtering by “{text}” ({key} to change)"),
        None => format!("Filtering by “{text}”"),
    }
}
/// The list when nothing matches the filter.
pub fn filter_no_match(query: &str) -> String {
    format!("Nothing here matches “{query}”. Press Esc to clear the filter.")
}
/// Status bar while filtering: how many of the folder's items match.
pub fn filtered_count(shown: &str, total: &str) -> String {
    format!("{shown} of {total} items match the filter")
}

// ─── Preview pane (see `crate::explorer::preview_pane`)
/// Tooltip of the toolbar button that shows or hides the pane.
pub const TOOLTIP_PREVIEW_PANE: &str = "Show or hide the preview pane";
/// Detail label: a file's size, or the size of several files together.
pub const DETAIL_SIZE: &str = "Size";
/// Detail label: the size of the files among several items, or in a folder.
pub const DETAIL_FILES_SIZE: &str = "Size of files";
/// Detail label.
pub const DETAIL_MODIFIED: &str = "Modified";
/// Detail label.
pub const DETAIL_CREATED: &str = "Created";
/// Detail label: read-only, hidden, system.
pub const DETAIL_ATTRIBUTES: &str = "Attributes";
/// Detail label: the folder an item is in, or the folder's own path.
pub const DETAIL_LOCATION: &str = "Location";
/// Detail label: what a folder holds.
pub const DETAIL_CONTAINS: &str = "Contains";
/// Detail label: what a folder holds that matches the filter.
pub const DETAIL_MATCHING: &str = "Matching";
/// Attribute names, as in Explorer's Properties.
pub const ATTRIBUTE_READ_ONLY: &str = "Read-only";
/// Attribute name.
pub const ATTRIBUTE_HIDDEN: &str = "Hidden";
/// Attribute name.
pub const ATTRIBUTE_SYSTEM: &str = "System";
/// Preview pane title when several items are selected.
pub fn items_selected(count: &str) -> String {
    format!("{count} items selected")
}
/// "3 folders, 12 files" (either part left out when there are none; "Nothing" for neither).
pub fn folders_and_files(folders: usize, files: usize) -> String {
    let folder_text = match folders {
        0 => None,
        1 => Some("1 folder".to_owned()),
        n => Some(format!("{} folders", shile_core::format::count(n))),
    };
    let file_text = match files {
        0 => None,
        1 => Some("1 file".to_owned()),
        n => Some(format!("{} files", shile_core::format::count(n))),
    };
    match (folder_text, file_text) {
        (Some(a), Some(b)) => format!("{a}, {b}"),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => "Nothing".to_owned(),
    }
}

// ─── Sidebar (see `crate::sidebar`)
/// Sidebar heading above the user's folders.
pub const SIDEBAR_FAVORITES: &str = "Favorites";
/// Sidebar heading above the drives.
pub const SIDEBAR_DRIVES: &str = "Drives";
/// Sidebar heading above saved network locations and computers on the network.
pub const SIDEBAR_NETWORK: &str = "Network";
/// Under an open folder in the sidebar's tree whose folders couldn't be read.
pub fn tree_failed(reason: &str) -> String {
    format!("Can't open: {reason}")
}
/// The folder tree's row for the folders above, while they're folded away or (`open`) showing.
pub fn tree_fold(count: usize, open: bool) -> String {
    if open {
        format!("Fold {count} folders")
    } else {
        format!("\u{2026} {count} folders above")
    }
}
/// Under FAVORITES when the user has removed every favorite.
pub fn favorites_empty(key: Option<&str>) -> String {
    match key {
        Some(key) => format!("Drag folders here, or press {key}"),
        None => "Drag folders here".to_owned(),
    }
}
/// The favorites' right-click menu: bring back Windows' main folders that were removed.
pub const FAVORITE_MENU_RESTORE: &str = "Restore Windows folders";
/// The NETWORK heading's refresh button.
pub const NETWORK_REFRESH: &str = "Look for computers again";
/// Under NETWORK while Windows looks for computers.
pub const NETWORK_SEARCHING: &str = "Looking for computers\u{2026}";
/// Under NETWORK when Windows found no computers.
pub const NETWORK_NONE_FOUND: &str = "No computers found";
/// Hovering "No computers found".
pub const NETWORK_NONE_FOUND_WHY: &str = "Windows only finds computers when Network discovery \
    is on (Settings \u{203a} Network & internet \u{203a} Advanced network settings \u{203a} \
    Advanced sharing settings). You can still type \\\\name in the address bar.";
/// Under NETWORK when Windows couldn't look for computers (or took too long).
pub const NETWORK_SEARCH_FAILED: &str = "Couldn't look for computers";

/// The name of a sidebar section, as its heading and on the settings page.
pub fn sidebar_section(section: shile_core::sidebar_layout::Section) -> &'static str {
    use shile_core::sidebar_layout::Section as S;
    match section {
        S::Favorites => SIDEBAR_FAVORITES,
        S::Tags => tags::SIDEBAR,
        S::Drives => SIDEBAR_DRIVES,
        S::Network => SIDEBAR_NETWORK,
    }
}
/// A section heading's right-click menu: move the section above the one before it.
pub const SECTION_MENU_UP: &str = "Move section up";
/// A section heading's right-click menu: move the section below the one after it.
pub const SECTION_MENU_DOWN: &str = "Move section down";
/// A section heading's right-click menu: stop showing the section.
pub const SECTION_MENU_HIDE: &str = "Hide section";
/// Right-click menus in the sidebar: open the settings page.
pub const SIDEBAR_MENU_SETTINGS: &str = "Sidebar settings\u{2026}";
/// The Home page's heading menus: open the settings page.
pub const HOME_MENU_SETTINGS: &str = "Home page settings\u{2026}";
/// On the Home page when every section is hidden.
pub const HOME_ALL_HIDDEN: &str = "Every section is hidden. Right-click here to show them.";
/// In the sidebar when every section is hidden.
pub const SIDEBAR_ALL_HIDDEN: &str = "Right-click to show sections";
/// Its right-click menu.
pub const SECTION_MENU_SHOW_ALL: &str = "Show all sections";

/// The name of one of the user's main folders.
pub fn known_folder(folder: shile_core::places::KnownFolder) -> &'static str {
    use shile_core::places::KnownFolder as K;
    match folder {
        K::Home => "User folder",
        K::Desktop => "Desktop",
        K::Documents => "Documents",
        K::Downloads => "Downloads",
        K::Pictures => "Pictures",
        K::Music => "Music",
        K::Videos => "Videos",
    }
}

/// What a drive is called when it has no name of its own (as in Explorer).
pub fn drive_kind(kind: shile_core::places::DriveKind) -> &'static str {
    use shile_core::places::DriveKind as K;
    match kind {
        K::Local => "Local Disk",
        K::Removable => "USB Drive",
        K::Network => "Network Drive",
        K::Optical => "DVD Drive",
        K::Ram => "RAM Disk",
        K::Unknown => "Drive",
    }
}

/// Free space under a drive, and in the status bar.
pub fn free_space(amount: &str) -> String {
    format!("{amount} free")
}

/// A drive's tooltip in the sidebar: "698 GB free of 931 GB".
pub fn free_of_total(free: &str, total: &str) -> String {
    format!("{free} free of {total}")
}
