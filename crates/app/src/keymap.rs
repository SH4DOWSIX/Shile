//! Every keyboard shortcut Shile has, in one place: the actions and their default keys.
//!
//! Shortcuts follow Windows conventions (PLAN.md §2.3). The user can change most of them
//! ([`crate::custom_keys`], which also installs them). Each binding belongs to a *context*, the part of the window that must have focus
//! for it to apply.
//!
//! Commands used now and then go behind **Ctrl+K**, then one more key ("Ctrl+K, P" pins a tab),
//! so the single combinations stay free for Phase 3's file operations (PLAN.md §10, task 12).
//! Ctrl may stay held for the second key too ("Ctrl+K, Ctrl+F" works as "Ctrl+K, F"), as people
//! often press them; the shortcut list only shows the plain form.
//! The list of shortcuts the user sees is [`crate::shortcut_list`].

use gpui::{Action, App, KeyBinding, Keystroke, Modifiers, actions};
use shile_core::grouping::GroupBy;
use shile_core::row_density::RowDensity;
use shile_core::sort::SortKey;
use shile_core::tags::Tag;
use shile_core::view_layout::IconSize;

/// Context of the whole window (split view).
pub const SHELL: &str = "Shell";
/// Context of a side of the window (its tabs and the folder view shown).
pub const PANE: &str = "Pane";
/// Context of the folder view (file list and toolbar).
pub const EXPLORER: &str = "Explorer";
/// Context of the path field while it is being edited.
pub const ADDRESS_BAR: &str = "AddressBar";
/// Context of the filter box in the toolbar.
pub const FILTER_BOX: &str = "FilterBox";
/// Context of a name being typed in place (a favorite, a workspace, an item in the list:
/// `crate::name_field`).
pub const NAME_FIELD: &str = "NameField";
/// Context of the command palette.
pub const COMMAND_PALETTE: &str = "CommandPalette";
/// Context of Quick Look's card (`crate::explorer::quick_look`).
pub const QUICK_LOOK: &str = "QuickLook";
/// Context of the Properties card (`crate::explorer::properties`).
pub const PROPERTIES: &str = "Properties";

actions!(
    shile,
    [
        /// Go back in history.
        GoBack,
        /// Go forward in history.
        GoForward,
        /// Go to the folder above.
        GoUp,
        /// Go to the Home page.
        GoHome,
        /// Re-read the current folder.
        Refresh,
        /// Type a path into the path field.
        EditPath,
        /// Leave the path field without going anywhere.
        CancelEditPath,
        /// Open the focused item (a folder opens in place).
        OpenSelected,
        /// Open the focused folder in a new tab.
        OpenSelectedInNewTab,
        /// Look at the focused item big, in Quick Look's card (Space).
        QuickLook,
        /// Quick Look: the item before.
        QuickLookPrevious,
        /// Quick Look: the item after.
        QuickLookNext,
        /// Quick Look: open the item shown with its program (a folder opens in place).
        QuickLookOpen,
        /// Close Quick Look.
        CloseQuickLook,
        /// Show the focused item's properties (or the folder's), in a card (Alt+Enter).
        ShowProperties,
        /// The Properties card: the item before.
        PropertiesPrevious,
        /// The Properties card: the item after.
        PropertiesNext,
        /// Close the Properties card.
        CloseProperties,
        /// Select every item.
        SelectAll,
        /// Move the cursor up one row.
        MoveUp,
        /// Move the cursor down one row.
        MoveDown,
        /// Move the cursor up one page.
        MovePageUp,
        /// Move the cursor down one page.
        MovePageDown,
        /// Move the cursor to the first row.
        MoveHome,
        /// Move the cursor to the last row.
        MoveEnd,
        /// Extend the selection up one row.
        ExtendUp,
        /// Extend the selection down one row.
        ExtendDown,
        /// Extend the selection up one page.
        ExtendPageUp,
        /// Extend the selection down one page.
        ExtendPageDown,
        /// Extend the selection to the first row.
        ExtendHome,
        /// Extend the selection to the last row.
        ExtendEnd,
        /// Move the cursor to the item on the left (the icons view).
        MoveLeft,
        /// Move the cursor to the item on the right (the icons view).
        MoveRight,
        /// Extend the selection to the item on the left (the icons view).
        ExtendLeft,
        /// Extend the selection to the item on the right (the icons view).
        ExtendRight,
        /// Show the folder as the details list.
        UseDetails,
        /// Show the folder in the column view (the tab stays in it from folder to folder).
        UseColumns,
        /// Put the keyboard in the filter box, reaching this folder (the filter as you type).
        FocusFilter,
        /// Put the keyboard in the search box, reaching this folder and its subfolders.
        SearchSubfolders,
        /// Put the keyboard in the search box, reaching the whole PC (from the index).
        SearchWholePc,
        /// Clear the filter (from the list).
        ClearFilter,
        /// Escape in the filter box: clear it, or go back to the list if it's already empty.
        LeaveFilter,
        /// Show or hide hidden items.
        ToggleHidden,
        /// Show or hide protected system files.
        ToggleProtected,
        /// Show or hide file name extensions.
        ToggleExtensions,
        /// Show or hide the preview pane.
        TogglePreviewPane,
        /// The next row density, going round: Compact, Standard, Comfortable.
        CycleRowDensity,
        /// Shade every other row of the list, or stop.
        ToggleRowShading,
        /// Give folders in the details list an arrow that opens them in place, or stop.
        ToggleExpandFolders,
        /// The next grouping of the details list, going round: none, type, dates, size.
        CycleGroupBy,
        /// Fold every group of the list away to its heading.
        CollapseAllGroups,
        /// Open every folded group of the list.
        ExpandAllGroups,
        /// Turn the sort order round (ascending / descending).
        ReverseSort,
        /// Forget the view this folder remembers (its sort order and columns).
        ResetFolderView,
        /// Make this folder's view (sort order and columns) every folder's. No shortcut on
        /// purpose: it forgets every other folder's view (palette and the headings' menu only).
        UseViewEverywhere,
        /// Add the current folder to favorites, or remove it.
        ToggleFavorite,
        /// Type a new name for the focused item, in place in the list.
        RenameSelected,
        /// Make an archive (zip, 7z, tar.gz) of the selected items, after asking for its name.
        CompressSelected,
        /// Take every colour tag off the selected items (Alt+0).
        ClearTags,
        /// Gather the selected items in the tray, or take them out of it.
        ToggleInTray,
        /// Copy the tray's items into the folder shown.
        CopyTrayHere,
        /// Move the tray's items into the folder shown.
        MoveTrayHere,
        /// Send the tray's items to the Recycle Bin.
        RecycleTray,
        /// Open the folder shown in File Explorer (the palette; no shortcut).
        OpenInExplorer,
        /// Take everything out of the tray.
        EmptyTray,
        /// Make a new folder here, named in place in the list.
        NewFolder,
        /// Make a new (text) file here, named in place in the list.
        NewFile,
        /// Send the selected items to the Recycle Bin.
        DeleteSelected,
        /// Delete the selected items for good, after asking.
        DeleteForGood,
        /// Put the selected items on the clipboard, to be copied where they're pasted.
        CopySelected,
        /// Put the selected items on the clipboard, to be moved where they're pasted.
        CutSelected,
        /// Copy or move the files on the clipboard into the folder shown.
        PasteHere,
        /// Put the selected items' paths (or the folder's) on the clipboard as text.
        CopyPath,
        /// Open the right-click menu for the selection (or the folder) from the keyboard.
        ShowContextMenu,
        /// Undo the last change to files (anywhere in Shile).
        Undo,
        /// Do the last undone change to files again.
        Redo,
        /// Stop typing a name in place, keeping the old one.
        CancelNaming,
        /// Keep a key inside a text field: it must never reach the list behind it (where
        /// Backspace goes Back, Del deletes files, Enter opens the selected item, Ctrl+V pastes).
        StayInField,
        /// Open a new tab.
        NewTab,
        /// Close the current tab.
        CloseTab,
        /// Go to the next tab.
        NextTab,
        /// Go to the previous tab.
        PreviousTab,
        /// Open the settings page (or go to it if it's open).
        OpenSettings,
        /// Open the settings page on its Sidebar category (the sidebar's menus; no shortcut).
        OpenSidebarSettings,
        /// Open the settings page on its Home page category (the Home page's menus; no shortcut).
        OpenHomeSettings,
        /// Open the settings page on its Search category.
        OpenSearchSettings,
        /// Bring back the most recently closed tab.
        ReopenClosedTab,
        /// Open a copy of the current tab beside it.
        DuplicateTab,
        /// Pin the current tab, or unpin it.
        TogglePinTab,
        /// Close every unpinned tab except the current one.
        CloseOtherTabs,
        /// Close the unpinned tabs to the right of the current one.
        CloseTabsToRight,
        /// Open the settings page on its list of keyboard shortcuts.
        ShowShortcuts,
        /// Split the window in two, or go back to one side.
        ToggleSplit,
        /// The split button: one side, then left | right, then top / bottom.
        CycleSplit,
        /// Compare the two sides' folders, or stop comparing.
        ToggleCompare,
        /// Move to the other side of a split window.
        SwitchSide,
        /// Show or hide the cards of copies and moves in progress (the operations panel).
        ToggleOperations,
        /// Open the command palette, or close it if it's open.
        ToggleCommandPalette,
        /// Close the command palette without doing anything.
        CloseCommandPalette,
        /// Draw everything one step bigger (UI scale).
        ScaleUp,
        /// Draw everything one step smaller (UI scale).
        ScaleDown,
        /// Draw everything at its normal size (100 %).
        ResetScale,
        /// Switch to the next workspace, going round.
        NextWorkspace,
        /// Start a new workspace (and name it).
        NewWorkspace,
        /// Type a new name for the workspace in use.
        RenameWorkspace,
        /// Open the settings page on its Workspaces category (menus and the palette; no shortcut).
        OpenWorkspaceSettings,
        /// Open a new window, with a new workspace.
        NewWindow,
        /// Close every window at once, so they all come back next time (the palette; no shortcut).
        QuitShile,
    ]
);

/// Switch to the workspace at this position in the list (the palette; no shortcut).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct SwitchWorkspace(pub usize);

/// Go to a tab by number (Ctrl+1 to Ctrl+8; Ctrl+9 is the last tab).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct ActivateTab(pub usize);

/// Sort the folder by a column (Ctrl+K, then 1 to 7, in the sort menu's order).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct SortBy(pub SortKey);

/// Put a colour tag on the selected items, or take it off (Alt+1 to 6, in the tags' order).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct ToggleTag(pub Tag);

/// Use a row density (the View menu and the palette; Ctrl+K, L goes round them instead).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct SetRowDensity(pub RowDensity);

/// Group the details list (the View menu and the palette; Ctrl+K, G goes round them instead).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct SetGroupBy(pub GroupBy);

/// Show the folder as icons this big (pixels; Ctrl+Shift+1 to 4, as in Explorer: extra large,
/// large, medium, small).
#[derive(Clone, PartialEq, Action)]
#[action(namespace = shile, no_json)]
pub struct UseIcons(pub u16);

/// The keys for [`UseIcons`] with each of [`IconSize::NAMED`], in that order (smallest first).
/// GPUI names a digit pressed with Shift by the character it types ("ctrl-!" for Ctrl+Shift+1
/// on a US keyboard), so those are bound too: US and UK keyboards' characters first, the plain
/// form last (menus and the shortcut list show the one bound last).
pub const ICON_SIZE_KEYS: [&[&str]; 4] = [
    &["ctrl-$", "ctrl-shift-4"],
    &["ctrl-#", "ctrl-£", "ctrl-shift-3"],
    &["ctrl-@", "ctrl-\"", "ctrl-shift-2"],
    &["ctrl-!", "ctrl-shift-1"],
];

/// The keys for [`UseDetails`] (Ctrl+Shift+6), as [`ICON_SIZE_KEYS`] explains.
const DETAILS_KEYS: [&str; 2] = ["ctrl-^", "ctrl-shift-6"];

/// The keys for [`UseColumns`] (Ctrl+Shift+7; Explorer has no column view, and Shile no tiles),
/// as [`ICON_SIZE_KEYS`] explains.
const COLUMNS_KEYS: [&str; 2] = ["ctrl-&", "ctrl-shift-7"];

/// The keys after Ctrl+K that sort by each key of [`SortKey::ALL`], in order.
const SORT_KEYS: [&str; 7] = [
    "ctrl-k 1", "ctrl-k 2", "ctrl-k 3", "ctrl-k 4", "ctrl-k 5", "ctrl-k 6", "ctrl-k 7",
];

/// Adds, for every "Ctrl+K, X", the same with Ctrl still held ("Ctrl+K, Ctrl+X"). The twins
/// go first, so each plain form stays the familiar key (the one bound last).
pub fn with_ctrl_held(defaults: Vec<KeyBinding>, cx: &App) -> Vec<KeyBinding> {
    let mut keys = Vec::new();
    for binding in &defaults {
        let [first, second] = binding.keystrokes() else {
            continue;
        };
        if !is_ctrl_k(first.inner()) || second.inner().modifiers != Modifiers::default() {
            continue;
        }
        let twin = format!("ctrl-k ctrl-{}", second.inner().key);
        match KeyBinding::load(
            &twin,
            binding.action().boxed_clone(),
            binding.predicate(),
            false,
            None,
            cx,
        ) {
            Ok(twin) => keys.push(twin),
            Err(e) => log::warn!("could not bind {twin}: {e}"),
        }
    }
    keys.extend(defaults);
    keys
}

fn is_ctrl_k(key: &Keystroke) -> bool {
    key.key == "k" && key.modifiers == Modifiers::control()
}

/// The contexts of the text fields in the folder view.
pub const FIELDS: [&str; 3] = [ADDRESS_BAR, FILTER_BOX, NAME_FIELD];

/// What every text field in the folder view keeps to itself (see [`defaults`]).
pub const FIELD_KEYS: [&str; 9] = [
    "backspace",
    "delete",
    "shift-delete",
    "enter",
    "ctrl-enter",
    "ctrl-c",
    "ctrl-x",
    "ctrl-v",
    "ctrl-shift-c",
];

/// Every default shortcut, in the order they're bound.
pub fn defaults() -> Vec<KeyBinding> {
    let mut keys = Vec::new();
    let pane = Some(PANE);
    keys.extend([
        KeyBinding::new("ctrl-t", NewTab, pane),
        // Menus show an action's most recently bound key, so the familiar one goes last.
        KeyBinding::new("ctrl-f4", CloseTab, pane),
        KeyBinding::new("ctrl-w", CloseTab, pane),
        KeyBinding::new("ctrl-pagedown", NextTab, pane),
        KeyBinding::new("ctrl-tab", NextTab, pane),
        KeyBinding::new("ctrl-pageup", PreviousTab, pane),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, pane),
        KeyBinding::new("ctrl-,", OpenSettings, pane),
        KeyBinding::new("ctrl-shift-t", ReopenClosedTab, pane),
        KeyBinding::new("ctrl-k d", DuplicateTab, pane),
        KeyBinding::new("ctrl-k p", TogglePinTab, pane),
        KeyBinding::new("ctrl-k o", CloseOtherTabs, pane),
        KeyBinding::new("ctrl-k right", CloseTabsToRight, pane),
        KeyBinding::new("f1", ShowShortcuts, pane),
    ]);
    let shell = Some(SHELL);
    keys.extend([
        KeyBinding::new("ctrl-\\", ToggleSplit, shell),
        KeyBinding::new("ctrl-k s", CycleSplit, shell),
        KeyBinding::new("f6", SwitchSide, shell),
        KeyBinding::new("ctrl-k b", ToggleCompare, shell),
        KeyBinding::new("ctrl-k q", ToggleOperations, shell),
        KeyBinding::new("ctrl-shift-p", ToggleCommandPalette, shell),
        KeyBinding::new("escape", CloseCommandPalette, Some(COMMAND_PALETTE)),
        // Quick Look's card (it has the keyboard while open)
        KeyBinding::new("space", CloseQuickLook, Some(QUICK_LOOK)),
        KeyBinding::new("escape", CloseQuickLook, Some(QUICK_LOOK)),
        KeyBinding::new("enter", QuickLookOpen, Some(QUICK_LOOK)),
        KeyBinding::new("left", QuickLookPrevious, Some(QUICK_LOOK)),
        KeyBinding::new("up", QuickLookPrevious, Some(QUICK_LOOK)),
        KeyBinding::new("right", QuickLookNext, Some(QUICK_LOOK)),
        KeyBinding::new("down", QuickLookNext, Some(QUICK_LOOK)),
        // The Properties card (it has the keyboard while open)
        KeyBinding::new("escape", CloseProperties, Some(PROPERTIES)),
        KeyBinding::new("alt-enter", CloseProperties, Some(PROPERTIES)),
        KeyBinding::new("up", PropertiesPrevious, Some(PROPERTIES)),
        KeyBinding::new("down", PropertiesNext, Some(PROPERTIES)),
        // Ctrl+Z / Ctrl+Y work here too ("Unblocked. Ctrl+Z blocks it again."): the card is a
        // dialog, outside the window's own keys.
        KeyBinding::new("ctrl-z", Undo, Some(PROPERTIES)),
        KeyBinding::new("ctrl-y", Redo, Some(PROPERTIES)),
        // UI scale, as in browsers (Ctrl++ for keyboards with a key of its own)
        KeyBinding::new("ctrl-+", ScaleUp, shell),
        KeyBinding::new("ctrl-=", ScaleUp, shell),
        KeyBinding::new("ctrl--", ScaleDown, shell),
        KeyBinding::new("ctrl-0", ResetScale, shell),
        // Workspaces
        KeyBinding::new("ctrl-k w", NextWorkspace, shell),
        KeyBinding::new("ctrl-k n", NewWorkspace, shell),
        KeyBinding::new("ctrl-k f2", RenameWorkspace, shell),
        KeyBinding::new("ctrl-n", NewWindow, shell),
        // Undo and redo changes to files. Text fields keep Ctrl+Z and Ctrl+Y for their own text
        // (they never pass them on); Ctrl+Shift+Z isn't bound, since text fields don't take it
        // and it would reach these from inside one.
        KeyBinding::new("ctrl-z", Undo, shell),
        KeyBinding::new("ctrl-y", Redo, shell),
    ]);
    const BY_NUMBER: [&str; 9] = [
        "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
    ];
    keys.extend(
        BY_NUMBER
            .iter()
            .zip(1..)
            .map(|(keys, n)| KeyBinding::new(keys, ActivateTab(n), pane)),
    );
    let explorer = Some(EXPLORER);
    // Keys a text field inside the folder view keeps from the list behind it, even when it has
    // no use for them itself (it hears them first, then passes on what it doesn't use):
    // Backspace in an empty field must not also go Back; Del must never delete files; Enter
    // must not also open the selected item; Ctrl+C with no text selected must not copy files,
    // nor Ctrl+V paste them.
    keys.extend(
        FIELDS
            .into_iter()
            .flat_map(|field| FIELD_KEYS.map(|k| KeyBinding::new(k, StayInField, Some(field)))),
    );
    keys.extend([
        // Navigation (as above, the familiar key of each action goes last)
        KeyBinding::new("backspace", GoBack, explorer),
        KeyBinding::new("alt-left", GoBack, explorer),
        KeyBinding::new("alt-right", GoForward, explorer),
        KeyBinding::new("alt-up", GoUp, explorer),
        KeyBinding::new("alt-home", GoHome, explorer),
        KeyBinding::new("ctrl-r", Refresh, explorer),
        KeyBinding::new("f5", Refresh, explorer),
        KeyBinding::new("alt-d", EditPath, explorer),
        KeyBinding::new("f4", EditPath, explorer),
        KeyBinding::new("ctrl-l", EditPath, explorer),
        KeyBinding::new("escape", CancelEditPath, Some(ADDRESS_BAR)),
        // Filter
        KeyBinding::new("ctrl-e", FocusFilter, explorer),
        KeyBinding::new("ctrl-f", FocusFilter, explorer),
        KeyBinding::new("ctrl-shift-f", SearchSubfolders, explorer),
        KeyBinding::new("f3", SearchWholePc, explorer),
        KeyBinding::new("escape", ClearFilter, explorer),
        KeyBinding::new("escape", LeaveFilter, Some(FILTER_BOX)),
        // What the list shows
        KeyBinding::new("ctrl-h", ToggleHidden, explorer),
        KeyBinding::new("ctrl-shift-h", ToggleProtected, explorer),
        KeyBinding::new("ctrl-k e", ToggleExtensions, explorer),
        KeyBinding::new("alt-p", TogglePreviewPane, explorer),
        KeyBinding::new("ctrl-k l", CycleRowDensity, explorer),
        KeyBinding::new("ctrl-k a", ToggleRowShading, explorer),
        KeyBinding::new("ctrl-k t", ToggleExpandFolders, explorer),
        KeyBinding::new("ctrl-k g", CycleGroupBy, explorer),
        // Sorting and the folder's view
        KeyBinding::new("ctrl-k r", ReverseSort, explorer),
        KeyBinding::new("ctrl-k backspace", ResetFolderView, explorer),
        // Favorites
        KeyBinding::new("ctrl-d", ToggleFavorite, explorer),
        KeyBinding::new("escape", CancelNaming, Some(NAME_FIELD)),
        // Arrow keys stay in a name field, not moving the list behind it.
        KeyBinding::new("up", StayInField, Some(NAME_FIELD)),
        KeyBinding::new("down", StayInField, Some(NAME_FIELD)),
        KeyBinding::new("pageup", StayInField, Some(NAME_FIELD)),
        KeyBinding::new("pagedown", StayInField, Some(NAME_FIELD)),
        // Changing files
        KeyBinding::new("f2", RenameSelected, explorer),
        KeyBinding::new("ctrl-shift-n", NewFolder, explorer),
        KeyBinding::new("ctrl-k f", NewFile, explorer),
        KeyBinding::new("ctrl-k z", CompressSelected, explorer),
        KeyBinding::new("alt-0", ClearTags, explorer),
        KeyBinding::new("ctrl-k c", ToggleInTray, explorer),
        KeyBinding::new("ctrl-k v", CopyTrayHere, explorer),
        KeyBinding::new("ctrl-k m", MoveTrayHere, explorer),
        KeyBinding::new("delete", DeleteSelected, explorer),
        KeyBinding::new("shift-delete", DeleteForGood, explorer),
        // Text fields inside the view have their own Ctrl+C / X / V (their context is nearer).
        KeyBinding::new("ctrl-c", CopySelected, explorer),
        KeyBinding::new("ctrl-x", CutSelected, explorer),
        KeyBinding::new("ctrl-v", PasteHere, explorer),
        KeyBinding::new("ctrl-shift-c", CopyPath, explorer),
        KeyBinding::new("menu", ShowContextMenu, explorer),
        KeyBinding::new("shift-f10", ShowContextMenu, explorer),
        // The list
        KeyBinding::new("enter", OpenSelected, explorer),
        KeyBinding::new("ctrl-enter", OpenSelectedInNewTab, explorer),
        KeyBinding::new("space", QuickLook, explorer),
        KeyBinding::new("alt-enter", ShowProperties, explorer),
        KeyBinding::new("ctrl-a", SelectAll, explorer),
        KeyBinding::new("up", MoveUp, explorer),
        KeyBinding::new("down", MoveDown, explorer),
        KeyBinding::new("pageup", MovePageUp, explorer),
        KeyBinding::new("pagedown", MovePageDown, explorer),
        KeyBinding::new("home", MoveHome, explorer),
        KeyBinding::new("end", MoveEnd, explorer),
        KeyBinding::new("shift-up", ExtendUp, explorer),
        KeyBinding::new("shift-down", ExtendDown, explorer),
        KeyBinding::new("shift-pageup", ExtendPageUp, explorer),
        KeyBinding::new("shift-pagedown", ExtendPageDown, explorer),
        KeyBinding::new("shift-home", ExtendHome, explorer),
        KeyBinding::new("shift-end", ExtendEnd, explorer),
        KeyBinding::new("left", MoveLeft, explorer),
        KeyBinding::new("right", MoveRight, explorer),
        KeyBinding::new("shift-left", ExtendLeft, explorer),
        KeyBinding::new("shift-right", ExtendRight, explorer),
    ]);
    // Layout, as in Explorer
    keys.extend(DETAILS_KEYS.map(|keystrokes| KeyBinding::new(keystrokes, UseDetails, explorer)));
    keys.extend(COLUMNS_KEYS.map(|keystrokes| KeyBinding::new(keystrokes, UseColumns, explorer)));
    for (keystrokes, (size, _)) in ICON_SIZE_KEYS.iter().zip(IconSize::NAMED) {
        keys.extend(
            keystrokes
                .iter()
                .map(|keystrokes| KeyBinding::new(keystrokes, UseIcons(size.px()), explorer)),
        );
    }
    keys.extend(
        ["alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6"]
            .iter()
            .zip(Tag::ALL)
            .map(|(keystrokes, tag)| KeyBinding::new(keystrokes, ToggleTag(tag), explorer)),
    );
    keys.extend(
        SORT_KEYS
            .iter()
            .zip(SortKey::ALL)
            .map(|(keystrokes, key)| KeyBinding::new(keystrokes, SortBy(key), explorer)),
    );
    keys
}
