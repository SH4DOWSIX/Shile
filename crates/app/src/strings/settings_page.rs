//! The settings page's text (see `crate::settings_page`): its search, categories, settings and the
//! picture beside them. Names of settings the View menu shows too are in [`super`].

// ─── The page itself
/// The search box's hint.
pub const SETTINGS_FIND: &str = "Find a setting";
/// The title over what a search found.
pub const SETTINGS_RESULTS: &str = "Results";
/// Shown when a search finds nothing.
pub const SETTINGS_NO_MATCH: &str = "No setting matches. Try another word.";
/// The button that puts a category's settings back.
pub const SETTINGS_RESET_PAGE: &str = "Reset this page";
/// The arrow that puts one setting (or a list's order) back.
pub const SETTING_RESET: &str = "Back to how it started";

// ─── The picture
pub const PICTURE_TITLE: &str = "What it looks like";
pub const PICTURE_ABOUT: &str =
    "An example that changes with your choices. These aren't your files.";
/// The picture's tab.
pub const PICTURE_FOLDER: &str = "Documents";
/// The tab beside it.
pub const PICTURE_OTHER_TAB: &str = "Pictures";
/// Before the previewed file's name.
pub const PICTURE_PREVIEW: &str = "Preview:";
/// The picture while every section is off.
pub const PICTURE_NOTHING: &str = "Every section is off";
/// Example names under the sidebar's and Home page's sections.
pub const PICTURE_FAVORITES: [&str; 2] = ["Documents", "Pictures"];
pub const PICTURE_DRIVES: [&str; 2] = ["Windows (C:)", "Data (D:)"];
pub const PICTURE_NETWORK: [&str; 1] = ["Living room PC"];
pub const PICTURE_RECENT: [&str; 2] = ["holiday.jpg", "notes.txt"];

// ─── The settings
/// Group in Appearance: the interface's size and the file list's rows.
pub const SETTINGS_SIZE_AND_SPACING: &str = "Size and spacing";
/// The button after the accent colours, for the user's own.
pub const ACCENT_CUSTOM: &str = "Custom";
/// The settings page's status bar.
pub const SETTINGS_SAVED_AS_YOU_GO: &str = "Changes are saved as you make them";

/// Category: theme and accent.
pub const SETTINGS_APPEARANCE: &str = "Appearance";
/// Group in Appearance.
pub const SETTINGS_COLOURS: &str = "Colours";
/// Setting.
pub const SETTING_THEME: &str = "Theme";
/// Extra words that find it in the search.
pub const SETTING_THEME_KEYWORDS: [&str; 3] = ["dark mode", "light mode", "night"];
/// Setting.
pub const SETTING_ACCENT: &str = "Accent colour";
/// Extra words that find it in the search.
pub const SETTING_ACCENT_KEYWORDS: [&str; 12] = [
    "color",
    "highlight",
    "mint",
    "blue",
    "amber",
    "rose",
    "violet",
    "teal",
    "custom",
    "picker",
    "hex",
    "hue",
];
/// The custom swatch's tooltip.
pub const ACCENT_CUSTOM_TOOLTIP: &str = "Pick your own colour";
/// The custom accent card's title.
pub const ACCENT_PICKER_TITLE: &str = "Custom accent colour";
/// Its preview's name for the accent in use.
pub const ACCENT_PICKER_CURRENT: &str = "Current";
/// Its preview's name for the colour picked.
pub const ACCENT_PICKER_NEW: &str = "New";
/// Its buttons.
pub const ACCENT_PICKER_CANCEL: &str = "Cancel";
pub const ACCENT_PICKER_USE: &str = "Use colour";

/// Setting: the Mica backdrop behind the title bar.
pub const SETTING_MICA: &str = "See-through title bar";
/// Its description.
pub const SETTING_MICA_ABOUT: &str = "Lets the desktop show softly through. Windows 11 only.";
/// Its extra search words.
pub const SETTING_MICA_KEYWORDS: [&str; 4] = ["mica", "transparent", "blur", "translucent"];
/// Group in Appearance, and the setting in it (its choices are `TabStyle::label`).
pub const SETTINGS_TABS: &str = "Tabs";
pub const SETTING_TAB_STYLE: &str = "Tab style";
/// Its extra search words: the styles' names too.
pub const SETTING_TAB_STYLE_KEYWORDS: [&str; 14] = [
    "tabs",
    "look",
    "shape",
    "design",
    "classic",
    "floating",
    "browser",
    "underline",
    "tinted",
    "strip",
    "outline",
    "solid",
    "slanted",
    "blocks",
];
/// Setting in Tabs: a slider.
pub const SETTING_TAB_FILL: &str = "Inactive tab background";
/// Its description.
pub const SETTING_TAB_FILL_ABOUT: &str = "How much the tabs you aren't looking at stand out.";
/// Its extra search words.
pub const SETTING_TAB_FILL_KEYWORDS: [&str; 6] = [
    "tabs",
    "strength",
    "opacity",
    "fill",
    "transparent",
    "visible",
];
/// Setting: UI scale (its choices are `UiScale::label`).
pub const SETTING_UI_SCALE: &str = "Interface size";
/// Its extra search words.
pub const SETTING_UI_SCALE_KEYWORDS: [&str; 6] =
    ["scale", "zoom", "bigger", "smaller", "text size", "font"];
/// Setting: row density (its choices are `RowDensity::label`).
pub const SETTING_ROW_DENSITY: &str = "Row spacing";
/// Its extra search words.
pub const SETTING_ROW_DENSITY_KEYWORDS: [&str; 5] =
    ["density", "compact", "comfortable", "height", "rows"];
/// Its extra search words.
pub const SETTING_SHADING_KEYWORDS: [&str; 3] = ["stripes", "zebra", "alternating"];
/// Description of "Expand folders in the list" (Phase 4 task 9).
pub const SETTING_EXPAND_FOLDERS_ABOUT: &str = "Adds an arrow beside each folder.";
/// Its extra search words.
pub const SETTING_EXPAND_FOLDERS_KEYWORDS: [&str; 4] = ["tree", "nested", "inline", "arrows"];

/// Category: what folder views show and how.
pub const SETTINGS_FILES: &str = "Files and folders";
/// Group in Files and folders.
pub const SETTINGS_SHOW: &str = "Show";
/// Setting description.
pub const SETTING_PROTECTED_ABOUT: &str =
    "Best left off: changing them can stop Windows from working.";
/// Setting description.
pub const SETTING_EXTENSIONS_ABOUT: &str =
    "Such as .pdf or .exe, so you can see what a file really is.";
/// Group in Files and folders.
pub const SETTINGS_FOLDER_VIEW: &str = "Folders";
/// Setting.
pub const SETTING_PREVIEW_PANE: &str = "Preview pane";
/// Its description.
pub const SETTING_PREVIEW_PANE_ABOUT: &str = "Shows the selected item at the right of the list.";
/// Setting.
pub const SETTING_FOLDER_SIZES: &str = "Folder sizes";
/// Its description.
pub const SETTING_FOLDER_SIZES_ABOUT: &str = "In the Size column. Not on network drives.";
/// Setting: the default layout (its choices are the View menu's).
pub const SETTING_LAYOUT: &str = "Show folders as";
/// Under it.
pub const SETTING_LAYOUT_ABOUT: &str = "Folders you changed yourself keep their own view.";
/// Finds it too.
pub const SETTING_LAYOUT_KEYWORDS: [&str; 5] = ["view", "layout", "default", "grid", "list"];
/// Setting: the default picture size.
pub const SETTING_ICON_SIZE: &str = "Picture size";
/// Under it.
pub const SETTING_ICON_SIZE_ABOUT: &str = "In folders shown as icons.";
/// Finds it too.
pub const SETTING_ICON_SIZE_KEYWORDS: [&str; 4] = ["icons", "thumbnails", "default", "view"];
/// Setting: the default grouping (its choices are the View menu's).
pub const SETTING_GROUP: &str = "Group folders by";
/// Under it.
pub const SETTING_GROUP_ABOUT: &str = "Puts headings in the list, such as one for each type.";
/// Finds it too.
pub const SETTING_GROUP_KEYWORDS: [&str; 4] = ["grouping", "headings", "default", "view"];
/// Setting (the default sort order; its choices are the `SORT_*` below).
pub const SETTING_SORT: &str = "Sort folders by";
/// Its description.
pub const SETTING_SORT_ABOUT: &str = "Folders you sorted yourself keep their own order.";
/// Extra words its search matches.
pub const SETTING_SORT_KEYWORDS: [&str; 4] = ["order", "default", "date", "size"];
// Sort choices (the "Sort folders by" drop-down).
pub const SORT_NAME_UP: &str = "Name, A to Z";
pub const SORT_NAME_DOWN: &str = "Name, Z to A";
pub const SORT_MODIFIED_DOWN: &str = "Date modified, newest first";
pub const SORT_MODIFIED_UP: &str = "Date modified, oldest first";
pub const SORT_CREATED_DOWN: &str = "Date created, newest first";
pub const SORT_CREATED_UP: &str = "Date created, oldest first";
pub const SORT_TYPE_UP: &str = "Type, A to Z";
pub const SORT_TYPE_DOWN: &str = "Type, Z to A";
pub const SORT_EXTENSION_UP: &str = "Extension, A to Z";
pub const SORT_EXTENSION_DOWN: &str = "Extension, Z to A";
pub const SORT_SIZE_DOWN: &str = "Size, largest first";
pub const SORT_SIZE_UP: &str = "Size, smallest first";
pub const SORT_ATTRIBUTES_UP: &str = "Attributes, A to Z";
pub const SORT_ATTRIBUTES_DOWN: &str = "Attributes, Z to A";
/// Setting.
pub const SETTING_COLUMNS: &str = "Columns";
/// Its description.
pub const SETTING_COLUMNS_ABOUT: &str =
    "Their order and widths, in folders without their own view.";
/// The button that does it.
pub const SETTING_COLUMNS_RESET: &str = "Reset columns";
/// Setting: folders that keep their own sort order or columns.
pub const SETTING_OWN_VIEWS: &str = "Folders with their own view";
/// Its description.
pub const SETTING_OWN_VIEWS_ABOUT: &str = "Folders you sorted or changed yourself.";
/// Extra words its search matches.
pub const SETTING_OWN_VIEWS_KEYWORDS: [&str; 4] = ["remember", "per folder", "sort", "columns"];
/// The button that forgets them all.
pub const SETTING_OWN_VIEWS_FORGET: &str = "Forget all";

/// "No folders" / "1 folder" / "12 folders".
pub fn own_view_count(count: usize) -> String {
    match count {
        0 => "No folders".to_owned(),
        1 => "1 folder".to_owned(),
        n => format!("{n} folders"),
    }
}

/// Category: what Shile opens with.
pub const SETTINGS_STARTUP: &str = "Start-up";
/// Group in Start-up.
pub const SETTINGS_WHEN_OPENING: &str = "When Shile opens";
/// Setting (its choices are `StartIn::label`s).
pub const SETTING_START_IN: &str = "Start in";
/// Its description.
pub const SETTING_START_IN_ABOUT: &str = "Pinned tabs always come back. With several workspaces, the last one you used opens as you left it.";
/// Extra words the settings search finds it by.
pub const SETTING_START_IN_KEYWORDS: [&str; 6] =
    ["session", "restore", "tabs", "home", "launch", "open"];
/// Setting.
pub const SETTING_START_FOLDER: &str = "Start folder";
/// Its description.
pub const SETTING_START_FOLDER_ABOUT: &str = "Used when Start in is \"A chosen folder\".";
/// Setting (its choices are `NewTabShows::label`s).
pub const SETTING_NEW_TAB: &str = "New tabs show";
/// Group in Start-up.
pub const SETTINGS_FROM_OUTSIDE: &str = "From other apps";
/// Setting (its choices are `OpenOutside::label`s).
pub const SETTING_OPEN_OUTSIDE: &str = "Open folders in";
/// Its description.
pub const SETTING_OPEN_OUTSIDE_ABOUT: &str =
    "When another app or a shortcut opens a folder and Shile is already running.";
/// Extra words the settings search finds it by.
pub const SETTING_OPEN_OUTSIDE_KEYWORDS: [&str; 5] =
    ["outside", "external", "single", "shortcut", "instance"];
/// Category: what the Home page shows and in which order.
pub const SETTINGS_HOME_PAGE: &str = "Home page";
/// The Home page's sections, as their headings and the settings page name them.
pub fn home_section(section: shile_core::home_layout::HomeSection) -> &'static str {
    use shile_core::home_layout::HomeSection as S;
    match section {
        S::Favorites => "Favorites",
        S::Drives => "Drives",
        S::Recent => super::HOME_RECENT,
    }
}
/// A Home page section's description on the settings page.
pub fn home_section_about(section: shile_core::home_layout::HomeSection) -> &'static str {
    use shile_core::home_layout::HomeSection as S;
    match section {
        S::Favorites => "A tile for each favorite folder.",
        S::Drives => "A tile for each drive, with its free space.",
        S::Recent => {
            "The files you opened lately. When off, Shile doesn't read Windows' Recent list at all."
        }
    }
}
/// Extra words the settings search finds the Home page's sections by.
pub const SETTING_HOME_SECTIONS_KEYWORDS: [&str; 9] = [
    "order", "move", "hide", "show", "arrange", "recent", "history", "privacy", "home",
];
/// Category: what the sidebar shows and in which order.
pub const SETTINGS_SIDEBAR: &str = "Sidebar";
/// Setting in it: the sections, in order.
pub const SETTINGS_SECTIONS: &str = "Sections, top to bottom";
/// A section's description on the settings page.
pub fn setting_section_about(section: shile_core::sidebar_layout::Section) -> &'static str {
    use shile_core::sidebar_layout::Section as S;
    match section {
        S::Favorites => "Your favorite folders.",
        S::Tags => "Your colour tags, and how many items have each.",
        S::Drives => "Drives with their free space, and the folder tree.",
        S::Network => "Saved places and computers. When off, Shile doesn't look for computers.",
    }
}
/// Extra words that find the sections in the search.
pub const SETTING_SECTIONS_KEYWORDS: [&str; 5] = ["order", "move", "hide", "show", "arrange"];
/// The arrow beside a section on the settings page that moves it up.
pub const SETTING_SECTION_UP: &str = "Move up";
/// The arrow beside a section on the settings page that moves it down.
pub const SETTING_SECTION_DOWN: &str = "Move down";
/// Group in Sidebar.
pub const SETTINGS_HIDDEN_PLACES: &str = "Hidden drives and network places";
/// Shown while nothing is hidden.
pub const SETTING_NOTHING_HIDDEN: &str = "Nothing hidden";
/// Its description.
pub const SETTING_NOTHING_HIDDEN_ABOUT: &str =
    "Right-click a drive or network place in the sidebar to hide it.";
/// The button that shows a hidden place again.
pub const SETTING_SHOW_PLACE: &str = "Show";
/// Extra words that find hidden places in the search.
pub const SETTING_HIDDEN_PLACES_KEYWORDS: [&str; 4] = ["drive", "computer", "network", "hidden"];
/// Group in Sidebar.
pub const SETTINGS_FOLDER_TREE: &str = "Folder tree";
/// Setting.
pub const SETTING_TREE_FOLLOWS: &str = "Open to the current folder";
/// Its description.
pub const SETTING_TREE_FOLLOWS_ABOUT: &str =
    "The tree opens to the folder you're in, and closes again when you move on.";
/// Extra words that find it in the search.
pub const SETTING_TREE_FOLLOWS_KEYWORDS: [&str; 4] = ["expand", "reveal", "follow", "auto"];

/// Shown in place of the folder while none is chosen.
pub const START_FOLDER_NONE: &str = "None chosen yet";
/// The button that opens Windows' folder picker.
pub const START_FOLDER_CHOOSE: &str = "Choose\u{2026}";
/// The folder picker's confirm button.
pub const START_FOLDER_PICK: &str = "Use this folder";
