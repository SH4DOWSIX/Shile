//! Where a search looks (Phase 5): the folder shown (the filter as you type), that folder and
//! everything below it, or the whole PC (from the name index, task 5). The search box shows
//! the reach in use as a small tag, and its panel lists the three with their keys.

/// Where a search looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Reach {
    /// The folder shown: its items thin down as you type (Ctrl+F).
    #[default]
    ThisFolder,
    /// The folder shown and every folder below it, walked in the background (Ctrl+Shift+F).
    Subfolders,
    /// Every internal drive, from the name index (F3; task 5).
    WholePc,
}

impl Reach {
    /// Whether results come from other folders than the one shown, so the list needs its
    /// Folder column.
    pub fn reaches_other_folders(self) -> bool {
        self != Self::ThisFolder
    }
}
