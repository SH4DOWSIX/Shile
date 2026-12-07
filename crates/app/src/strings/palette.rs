//! The command palette's text (see `crate::command_palette`): its field, section headings, and
//! each command's name with a few extra words it can also be found by.

/// A command's name as listed, and other words that find it (never shown).
#[derive(Clone, Copy, Debug)]
pub struct CommandText {
    pub label: &'static str,
    pub keywords: &'static str,
}

pub(super) const fn text(label: &'static str, keywords: &'static str) -> CommandText {
    CommandText { label, keywords }
}

/// Placeholder of the palette's field.
pub const PLACEHOLDER: &str = "Type a command or a folder name";
/// Section headings.
pub const SECTION_COMMANDS: &str = "Commands";
pub const SECTION_FAVORITES: &str = "Favorites";
pub const SECTION_RECENT: &str = "Recent folders";
/// Shown when nothing matches what was typed.
pub const NOTHING_FOUND: &str = "No command or folder matches.";

// ─── Moving around
pub const GO_BACK: CommandText = text("Go back", "previous history");
pub const GO_FORWARD: CommandText = text("Go forward", "next history");
pub const GO_UP: CommandText = text("Go up to the folder above", "parent");
pub const GO_HOME: CommandText = text("Go to the Home page", "start drives recent files");
pub const REFRESH: CommandText = text("Refresh", "reload read again update");
pub const EDIT_PATH: CommandText = text("Type a path", "address location go to folder");
pub const FOCUS_FILTER: CommandText = text("Filter this folder", "search find");
pub const SEARCH_SUBFOLDERS: CommandText = text(
    "Search this folder and its subfolders",
    "find recursive below inside",
);
pub const SEARCH_WHOLE_PC: CommandText =
    text("Search the whole PC", "find everything index all drives");
pub const OPEN_SEARCH_SETTINGS: CommandText =
    text("Open search settings", "whole pc index drives rebuild");

// ─── The list
pub const OPEN_SELECTED: CommandText = text("Open the selected item", "run launch");
pub const OPEN_IN_NEW_TAB: CommandText = text("Open the selected folder in a new tab", "");
pub const QUICK_LOOK: CommandText = text(
    "Quick Look: see the selected item big",
    "preview space peek view",
);
pub const SHOW_PROPERTIES: CommandText = text(
    "Properties of the selected item",
    "details info size dates attributes sha256 hash checksum fingerprint alt enter",
);
pub const SELECT_ALL: CommandText = text("Select all", "everything");
pub const RENAME_SELECTED: CommandText =
    text("Rename the selected items", "name change f2 batch many");
/// The command that puts `tag` on the selected items, or takes it off.
pub const fn toggle_tag(tag: shile_core::tags::Tag) -> CommandText {
    use shile_core::tags::Tag;
    match tag {
        Tag::Red => text("Tag: Urgent on or off", "red colour label mark"),
        Tag::Orange => text("Tag: To do on or off", "orange colour label mark"),
        Tag::Yellow => text("Tag: Waiting on or off", "yellow colour label mark"),
        Tag::Green => text("Tag: Done on or off", "green colour label mark"),
        Tag::Blue => text("Tag: Work on or off", "blue colour label mark"),
        Tag::Purple => text("Tag: Personal on or off", "purple colour label mark"),
    }
}
pub const CLEAR_TAGS: CommandText = text(
    "Take all tags off the selected items",
    "remove clear colour label untag",
);
pub const TOGGLE_IN_TRAY: CommandText = text(
    "Tray: add the selected items, or take them out",
    "collect gather collection basket shelf",
);
pub const COPY_TRAY_HERE: CommandText = text(
    "Tray: copy everything in it here",
    "collection gathered paste basket shelf",
);
pub const MOVE_TRAY_HERE: CommandText = text(
    "Tray: move everything in it here",
    "collection gathered paste basket shelf",
);
pub const RECYCLE_TRAY: CommandText = text(
    "Tray: send everything in it to the Recycle Bin",
    "collection gathered delete basket shelf",
);
pub const EMPTY_TRAY: CommandText = text(
    "Tray: empty it (the files stay where they are)",
    "collection clear take out basket shelf",
);
pub const COMPRESS_SELECTED: CommandText = text(
    "Compress the selected items",
    "archive zip 7z tar gz pack make create smaller password",
);
pub const NEW_FOLDER: CommandText = text("New folder", "create make directory add");
pub const NEW_FILE: CommandText = text("New file", "create make text document txt add");
pub const DELETE_FOR_GOOD: CommandText = text(
    "Delete the selected items permanently (asks first)",
    "remove erase shift+del for good forever skip recycle bin",
);
pub const COPY_SELECTED: CommandText =
    text("Copy the selected items", "clipboard duplicate ctrl+c");
pub const CUT_SELECTED: CommandText = text("Cut the selected items", "clipboard move ctrl+x");
pub const PASTE_HERE: CommandText = text("Paste", "clipboard copy move here ctrl+v");
pub const OPEN_IN_EXPLORER: CommandText = text(
    "Open this folder in File Explorer",
    "windows external other program default",
);
pub const COPY_PATH: CommandText = text(
    "Copy path",
    "copy as path location address full name clipboard text",
);
pub const DELETE_SELECTED: CommandText = text(
    "Delete the selected items (to the Recycle Bin)",
    "remove erase trash bin del",
);

/// "Undo rename" / "Redo rename": what Ctrl+Z / Ctrl+Y would do now.
pub fn step_command(undo: bool, kind: shile_core::file_ops::Kind) -> CommandText {
    text(
        super::file_ops::step_label(undo, kind),
        "undo redo back again revert ctrl+z ctrl+y",
    )
}

// ─── What shows
pub const SHOW_HIDDEN: CommandText = text("Show hidden items", "files folders");
pub const HIDE_HIDDEN: CommandText = text("Stop showing hidden items", "files folders");
pub const SHOW_PROTECTED: CommandText = text("Show protected system files", "hidden");
pub const HIDE_PROTECTED: CommandText = text("Stop showing protected system files", "hidden");
pub const SHOW_EXTENSIONS: CommandText = text("Show file extensions", "names type");
pub const HIDE_EXTENSIONS: CommandText = text("Hide file extensions", "names type");
pub const SHOW_PREVIEW: CommandText = text("Show the preview pane", "details panel");
pub const HIDE_PREVIEW: CommandText = text("Hide the preview pane", "details panel");
pub const SCALE_UP: CommandText = text(
    "Make everything bigger",
    "zoom in ui scale size larger text font",
);
pub const SCALE_DOWN: CommandText = text(
    "Make everything smaller",
    "zoom out ui scale size text font",
);
pub const SCALE_RESET: CommandText = text(
    "Make everything its normal size",
    "zoom reset ui scale size 100 actual text font",
);
pub const SHADE_ROWS: CommandText = text("Shade alternate rows", "stripes zebra lines");
pub const STOP_SHADING: CommandText = text("Stop shading alternate rows", "stripes zebra lines");
pub const EXPAND_FOLDERS: CommandText = text(
    "Expand folders in the list",
    "tree nested inline arrows open",
);
pub const STOP_EXPANDING: CommandText = text(
    "Stop expanding folders in the list",
    "tree nested inline arrows flat",
);
pub const CYCLE_DENSITY: CommandText = text(
    "Change row spacing",
    "density compact comfortable standard rows height",
);
pub const DENSITY_COMPACT: CommandText = text("Use compact rows", "density spacing height small");
pub const DENSITY_STANDARD: CommandText = text("Use standard rows", "density spacing height");
pub const DENSITY_COMFORTABLE: CommandText =
    text("Use comfortable rows", "density spacing height large tall");

/// The command that packs the rows as `density` says.
pub const fn use_density(density: shile_core::row_density::RowDensity) -> CommandText {
    use shile_core::row_density::RowDensity;
    match density {
        RowDensity::Compact => DENSITY_COMPACT,
        RowDensity::Standard => DENSITY_STANDARD,
        RowDensity::Comfortable => DENSITY_COMFORTABLE,
    }
}
pub const USE_DETAILS: CommandText = text("Show as details", "layout list rows columns view");
pub const USE_COLUMNS: CommandText = text(
    "Show as columns",
    "layout column view miller columns finder tree browse",
);
pub const USE_ICONS_SMALL: CommandText = text(
    "Show as small icons",
    "layout grid thumbnails pictures view",
);
pub const USE_ICONS_MEDIUM: CommandText = text(
    "Show as medium icons",
    "layout grid thumbnails pictures view",
);
pub const USE_ICONS_LARGE: CommandText = text(
    "Show as large icons",
    "layout grid thumbnails pictures view big",
);
pub const USE_ICONS_EXTRA_LARGE: CommandText = text(
    "Show as extra large icons",
    "layout grid thumbnails pictures view big huge",
);
/// The commands for [`shile_core::view_layout::IconSize::NAMED`], in that order.
pub const USE_ICONS: [CommandText; 4] = [
    USE_ICONS_SMALL,
    USE_ICONS_MEDIUM,
    USE_ICONS_LARGE,
    USE_ICONS_EXTRA_LARGE,
];
pub const GROUP_BY_NONE: CommandText = text("Stop grouping", "group headings none ungroup");
pub const GROUP_BY_TYPE: CommandText = text("Group by type", "headings kind");
pub const GROUP_BY_MODIFIED: CommandText = text(
    "Group by date modified",
    "headings today yesterday week month time",
);
pub const GROUP_BY_CREATED: CommandText = text(
    "Group by date created",
    "headings today yesterday week month time",
);
pub const GROUP_BY_SIZE: CommandText = text("Group by size", "headings small large big");
pub const CYCLE_GROUP_BY: CommandText =
    text("Change grouping", "group headings type date size none");
pub const COLLAPSE_GROUPS: CommandText = text("Collapse all groups", "fold close headings hide");
pub const EXPAND_GROUPS: CommandText = text("Expand all groups", "unfold open headings show");

/// The command that groups the list by `by`.
pub const fn group_by(by: shile_core::grouping::GroupBy) -> CommandText {
    use shile_core::grouping::GroupBy;
    match by {
        GroupBy::None => GROUP_BY_NONE,
        GroupBy::Type => GROUP_BY_TYPE,
        GroupBy::Modified => GROUP_BY_MODIFIED,
        GroupBy::Created => GROUP_BY_CREATED,
        GroupBy::Size => GROUP_BY_SIZE,
    }
}
pub const ADD_FAVORITE: CommandText = text("Add this folder to favorites", "star pin bookmark");
pub const REMOVE_FAVORITE: CommandText =
    text("Remove this folder from favorites", "star unpin bookmark");

// ─── Sorting and the folder's view
pub const SORT_BY_NAME: CommandText = text("Sort by name", "order");
pub const SORT_BY_MODIFIED: CommandText = text("Sort by date modified", "order newest time");
pub const SORT_BY_CREATED: CommandText = text("Sort by date created", "order newest time");
pub const SORT_BY_TYPE: CommandText = text("Sort by type", "order kind");
pub const SORT_BY_EXTENSION: CommandText = text("Sort by extension", "order type");
pub const SORT_BY_SIZE: CommandText = text("Sort by size", "order largest biggest");
pub const SORT_BY_ATTRIBUTES: CommandText = text("Sort by attributes", "order hidden read-only");
pub const REVERSE_SORT: CommandText = text(
    "Reverse the sort order",
    "ascending descending order turn round",
);
pub const RESET_VIEW: CommandText = text(
    "Reset this folder's view",
    "sort order columns forget default",
);
pub const USE_VIEW_EVERYWHERE: CommandText = text(
    "Use this folder's view for every folder",
    "sort order columns default all",
);

/// The command that sorts by `key`.
pub const fn sort_by(key: shile_core::sort::SortKey) -> CommandText {
    use shile_core::sort::SortKey;
    match key {
        SortKey::Name => SORT_BY_NAME,
        SortKey::Modified => SORT_BY_MODIFIED,
        SortKey::Created => SORT_BY_CREATED,
        SortKey::Type => SORT_BY_TYPE,
        SortKey::Extension => SORT_BY_EXTENSION,
        SortKey::Size => SORT_BY_SIZE,
        SortKey::Attributes => SORT_BY_ATTRIBUTES,
    }
}

// ─── Tabs
pub const NEW_TAB: CommandText = text("New tab", "open");
pub const CLOSE_TAB: CommandText = text("Close tab", "");
pub const REOPEN_TAB: CommandText = text("Reopen closed tab", "undo close restore");
pub const NEXT_TAB: CommandText = text("Next tab", "switch");
pub const PREVIOUS_TAB: CommandText = text("Previous tab", "switch");
pub const DUPLICATE_TAB: CommandText = text("Duplicate tab", "copy clone");
pub const PIN_TAB: CommandText = text("Pin tab", "keep");
pub const UNPIN_TAB: CommandText = text("Unpin tab", "");
pub const CLOSE_OTHER_TABS: CommandText = text("Close other tabs", "");
pub const CLOSE_TABS_RIGHT: CommandText = text("Close tabs to the right", "");

// ─── The window
pub const SPLIT_ON: CommandText = text("Split the window in two", "split view dual pane");
pub const SPLIT_OFF: CommandText = text("Go back to one side", "split view single pane");
pub const TOGGLE_OPERATIONS: CommandText = text(
    "Show or hide copies and moves in progress",
    "operations progress copying moving queue panel",
);
pub const SPLIT_CYCLE: CommandText = text(
    "Change the split layout",
    "split view left right top bottom one side",
);
pub const SWITCH_SIDE: CommandText = text("Move to the other side", "split view switch pane");

// ─── Settings
pub const OPEN_SETTINGS: CommandText = text("Open settings", "preferences options");
pub const SIDEBAR_SETTINGS: CommandText = text("Sidebar settings", "sections drives network");
pub const HOME_SETTINGS: CommandText = text("Home page settings", "sections recent files");
pub const SHOW_SHORTCUTS: CommandText =
    text("Keyboard shortcuts", "keys keybindings hotkeys list help");
