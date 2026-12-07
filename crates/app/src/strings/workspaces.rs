//! Workspaces' text (see `crate::workspaces`): the title bar's menu, the settings page's
//! Workspaces category, and the palette's workspace commands.

use super::palette::CommandText;

const fn text(label: &'static str, keywords: &'static str) -> CommandText {
    CommandText { label, keywords }
}

// ─── The title bar's menu
/// The menu's heading.
pub const HEADING: &str = "Workspaces";
pub const NEW: &str = "New workspace";
pub const NEW_WINDOW: &str = "New window";
pub const SETTINGS: &str = "Workspace settings…";

/// "Rename “Work”".
pub fn rename(name: &str) -> String {
    format!("Rename \u{201c}{name}\u{201d}")
}

/// "Delete “Work”".
pub fn delete(name: &str) -> String {
    format!("Delete \u{201c}{name}\u{201d}")
}

/// What a Delete item says after its first click: one more deletes.
pub fn confirm_delete(name: &str) -> String {
    format!("Click again to delete \u{201c}{name}\u{201d}")
}

/// "1 tab", "4 tabs".
pub fn tab_count(tabs: usize) -> String {
    if tabs == 1 {
        "1 tab".to_owned()
    } else {
        format!("{tabs} tabs")
    }
}

/// The hint beside a workspace another window shows: "3 tabs · other window".
pub fn in_other_window(tabs: usize) -> String {
    format!("{} \u{b7} {OTHER_WINDOW}", tab_count(tabs))
}

/// Said of a workspace another window shows.
pub const OTHER_WINDOW: &str = "other window";

// ─── The settings page
pub const CATEGORY: &str = "Workspaces";
pub const GROUP: &str = "Your workspaces";
/// About "New workspace".
pub const NEW_ABOUT: &str = "A separate set of tabs, kept just as you leave them. Closing a window \
    forgets its workspace unless you renamed it.";
/// Its button.
pub const CREATE: &str = "Create";
pub const LIST_KEYWORDS: [&str; 5] = ["tabs", "sets", "session", "groups", "projects"];
/// Beside the name of the one this window shows.
pub const IN_USE: &str = "This window";
/// Beside the name of one another window shows.
pub const ELSEWHERE: &str = "Another window";
pub const SWITCH: &str = "Switch to";
/// The Switch button of one another window shows: brings that window forward.
pub const SHOW: &str = "Show window";
pub const RENAME: &str = "Rename";
pub const DELETE: &str = "Delete";
/// What Delete says after its first click.
pub const CONFIRM: &str = "Click again";
pub const UP: &str = "Move up";
pub const DOWN: &str = "Move down";

// ─── The palette and the list of shortcuts
pub const SECTION: &str = "Workspaces";
pub const NEXT_WORKSPACE: CommandText = text("Switch to the next workspace", "tabs sets");
pub const NEW_WORKSPACE: CommandText = text("New workspace", "tabs sets add create");
pub const RENAME_WORKSPACE: CommandText = text("Rename this workspace", "tabs sets name");
pub const NEW_WINDOW_COMMAND: CommandText = text("New window", "workspace open another second");
/// Closing windows one by one brings back only the last; quitting keeps them all.
pub const QUIT: CommandText = text(
    "Quit Shile, keeping every window for next time",
    "exit close all windows",
);
pub const WORKSPACE_SETTINGS: CommandText =
    text("Workspace settings", "tabs sets delete rename order");
