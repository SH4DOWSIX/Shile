//! Text about drag and drop (`crate::drag_drop`). The captions are drawn by Windows under the
//! dragged picture, as in Explorer: `%1` stands for the folder's name, drawn highlighted.

/// Caption while a drop would move the items.
pub const MOVE_TO: &str = "Move to %1";
/// Caption while a drop would copy the items.
pub const COPY_TO: &str = "Copy to %1";
/// Caption while a drop would make shortcuts (Explorer's words).
pub const LINK_IN: &str = "Create link in %1";
/// The right-drag menu's items (Explorer's words).
pub const MENU_COPY_HERE: &str = "Copy here";
pub const MENU_MOVE_HERE: &str = "Move here";
pub const MENU_LINK_HERE: &str = "Create shortcuts here";
pub const MENU_CANCEL: &str = "Cancel";
/// Caption over FAVORITES.
pub const ADD_TO_FAVORITES: &str = "Add to favorites";
/// Files (not folders) dropped on FAVORITES.
pub const ONLY_FOLDERS: &str = "Only folders can be favorites.";
/// Folders dragged out of an archive onto FAVORITES.
pub const PACKED_FAVORITE: &str =
    "A folder inside an archive can't be a favorite. Extract it first.";
/// Some folders dropped on FAVORITES have names Shile can't show (not valid Unicode).
pub const SOME_FOLDERS_NOT_ADDED: &str =
    "Some folders couldn't be added to favorites: their names have characters Shile can't show.";
/// An item to drag couldn't be found (moved or deleted meanwhile, say).
pub const CANT_DRAG: &str =
    "These items can't be dragged: one of them may have been moved or deleted.";
/// An item's full path is longer than Windows' drag and drop can carry.
pub const TOO_LONG_TO_DRAG: &str = "This item's location is too long to drag (Windows stops at      260 characters). Copy and paste it instead.";
