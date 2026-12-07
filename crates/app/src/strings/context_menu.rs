//! Text of the file list's and the sidebar's right-click menus (`crate::explorer::context_menu`):
//! Shile's own entries at their top, and what's said when Windows' menu can't be shown.

use shile_core::file_ops::Kind;
use shile_platform::shell_menu::MenuError;

pub const OPEN_IN_NEW_TAB: &str = "Open in new tab";
/// On one search result: go to the folder it's in, with it selected.
pub const OPEN_LOCATION: &str = "Open file location";
pub const OPEN_ON_OTHER_SIDE: &str = "Open on the other side";
/// As Windows 11's Explorer words it.
pub const OPEN_IN_TERMINAL: &str = "Open in Terminal";
pub const ADD_TO_FAVORITES: &str = "Add to favorites";
pub const REMOVE_FROM_FAVORITES: &str = "Remove from favorites";
pub const COPY_PATH: &str = "Copy path";
/// Opens the card for making an archive.
pub const COMPRESS: &str = "Compress\u{2026}";
pub const MOVE_TO_NEW_FOLDER: &str = "Move to new folder";
/// A drive or network place in the sidebar: stop showing it there (nothing happens to it).
pub const HIDE_FROM_SIDEBAR: &str = "Hide from sidebar";
/// A favorite: give it a name of its own in the sidebar (the folder keeps its name; Windows'
/// own Rename, which renames the folder, is left out of a favorite's menu).
pub const RENAME_FAVORITE: &str = "Rename favorite";
/// The empty space's submenus and entries, as Explorer's.
pub const VIEW: &str = "View";
pub const SORT_BY: &str = "Sort by";
pub const REFRESH: &str = "Refresh";

/// "Undo rename" (`undo`) or "Redo rename", as the palette words it.
pub fn step(undo: bool, kind: Option<Kind>) -> String {
    match kind {
        Some(kind) => super::file_ops::step_label(undo, kind).to_owned(),
        None if undo => "Undo".to_owned(),
        None => "Redo".to_owned(),
    }
}

/// Title when Open in Terminal failed (the reason, from `shile_platform::terminal`, follows).
pub const COULDNT_OPEN_TERMINAL: &str = "Couldn't open a terminal";

/// Title when the menu couldn't be shown.
pub const COULDNT_SHOW: &str = "Couldn't show the menu";

/// Why the menu couldn't be shown, as a sentence.
pub fn reason(e: &MenuError) -> String {
    match e {
        MenuError::Start(_) => "Shile couldn't start the helper that shows Windows' menu. Try \
             again; if it keeps happening, restart Shile."
            .to_owned(),
        MenuError::Muddled(_) => "Windows' menu couldn't be shown. Try again.".to_owned(),
        MenuError::NotAnswering => "Windows' menu stopped answering: a program that adds entries \
             to it got stuck, so the menu was closed. Shile is fine; try again."
            .to_owned(),
        MenuError::Ended => "Windows' menu closed unexpectedly: a program that adds entries to it \
             may have crashed. Shile is fine; try again."
            .to_owned(),
        MenuError::Failed(why) => format!("Windows said: {why}"),
    }
}

/// A choice from the menu when the folder or the selection changed while it was open.
pub const CHANGED_MEANWHILE: &str =
    "The folder changed while the menu was open, so nothing was done. Try again.";

/// The sidebar's Rename, when the folder isn't in the list of the folder above it once that's
/// opened (moved meanwhile, or not shown there).
pub const NOT_FOUND_TO_RENAME: &str =
    "That folder isn't in the list here any more, so it can't be renamed from the sidebar.";

/// Undo or Redo chosen when what it would do changed while the menu was open.
pub const STEP_CHANGED_MEANWHILE: &str = "Something else changed while the menu was open, so \
     nothing was undone or redone. Ctrl+Z and Ctrl+Y undo and redo the newest change.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_say_shile_is_fine_when_an_add_on_misbehaves() {
        assert!(reason(&MenuError::NotAnswering).contains("Shile is fine"));
        assert!(reason(&MenuError::Ended).contains("Shile is fine"));
        assert_eq!(
            reason(&MenuError::Failed("Element not found.".into())),
            "Windows said: Element not found."
        );
    }
}
