//! Text for the toolbar's file buttons (Phase 3 task 14; see `crate::explorer::action_buttons`).

/// A button's tooltip: its name, then the key that does the same, if there is one
/// ("Cut (Ctrl+X)").
pub fn tooltip(name: &str, key: Option<&str>) -> String {
    match key {
        Some(key) => format!("{name} ({key})"),
        None => name.to_owned(),
    }
}

/// The labelled buttons shown while nothing is selected.
pub const PASTE: &str = "Paste";
pub const NEW_FOLDER: &str = "New folder";

/// The icon-only buttons shown while something is selected (their tooltips).
pub const MOVE_TO: &str = "Move to";
pub const CUT: &str = "Cut";
pub const COPY: &str = "Copy";
pub const RENAME: &str = "Rename";
pub const DELETE: &str = "Delete (to the Recycle Bin)";
/// Delete's row in the "⋯" menu (its key shows beside it).
pub const DELETE_ROW: &str = "Delete";

/// The "⋯" button that holds the file buttons while the window is split side by side.
pub const MORE: &str = "File actions";

/// The Move to menu.
pub const MOVE_TO_HEADING: &str = "Move to";
pub const MOVE_TO_NEW_FOLDER: &str = "New folder…";
pub const MOVE_TO_FAVORITES: &str = "Favorites";
/// With no favorites (other than the folder shown) to offer.
pub const MOVE_TO_NO_FAVORITES: &str = "Favorites you add show here";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tooltip_names_the_key_when_there_is_one() {
        assert_eq!(tooltip(CUT, Some("Ctrl+X")), "Cut (Ctrl+X)");
        assert_eq!(tooltip(MOVE_TO, None), "Move to");
    }
}
