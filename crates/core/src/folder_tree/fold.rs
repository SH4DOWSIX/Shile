//! Folding the folder tree (owner, 2026-12-08): when the part in use is deep, the levels between the
//! drive and the last few are folded away ([`Fold`]), so the tree starts again at the left and names
//! stay readable.
//!
//! - The part in use ([`FolderTree::focus`]) is the folder revealed, or the one the user last opened
//!   with its arrow: nothing shows more than [`LEVELS_SHOWN`] levels in.
//! - The tree goes on starting from the same folder while the user stays just below it, so rows
//!   don't shift at every click.
//! - Only one part of a drive is open that deep: others close when it's left, so they don't come
//!   back in the way when the folded levels are shown.

use super::{Arrow, FolderTree, key, path_to};
use crate::{Location, Visibility};

/// The most levels shown below a drive, or below the row of the folded ones.
const LEVELS_SHOWN: usize = 4;
/// How many levels show above the deepest one when those before them are folded afresh.
const LEVELS_ABOVE: usize = 2;

/// The levels between a drive and where the tree starts again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The folder the tree starts again from.
    pub(super) top: Location,
    /// The folder `top` is in: the last one folded.
    above: Location,
    /// How many folders are folded.
    pub count: usize,
    /// The user clicked to see them: nothing is folded for now.
    pub open: bool,
}

impl Fold {
    /// The last folder folded (its path names them all).
    pub fn above(&self) -> &Location {
        &self.above
    }

    /// The fold for a tree open along `path` (from its root down) to show folders `deepest` levels
    /// below the root, or `None` if they fit as they are.
    fn new(path: &[Location], deepest: usize) -> Option<Self> {
        if deepest <= LEVELS_SHOWN {
            return None;
        }
        // Without the root: its own row always shows.
        let count = deepest - LEVELS_ABOVE - 1;
        Some(Self {
            top: path.get(count + 1)?.clone(),
            above: path.get(count)?.clone(),
            count,
            open: false,
        })
    }

    /// Whether the tree can go on starting from the same folder.
    fn still_fits(&self, path: &[Location], deepest: usize) -> bool {
        path.iter()
            .position(|l| l.same_folder(&self.top))
            .is_some_and(|top| (top + 1..top + LEVELS_SHOWN).contains(&deepest))
    }
}

impl FolderTree {
    /// Folds the tree around the part now in use: open along `path` (from its root down), showing
    /// folders `deepest` levels below the root. Closes what's open too deep elsewhere on the drive.
    pub(super) fn focus(&mut self, path: &[Location], deepest: usize) {
        let Some(root) = path.first() else {
            return;
        };
        let fold = self
            .folds
            .remove(&key(root))
            .filter(|fold| fold.still_fits(path, deepest))
            .or_else(|| Fold::new(path, deepest));
        for node in self.nodes.values_mut().filter(|node| node.expanded) {
            let to_node = path_to(&node.location);
            let same_drive = to_node.first().is_some_and(|r| r.same_folder(root));
            if !same_drive || path.iter().any(|l| l.same_folder(&node.location)) {
                continue;
            }
            // Where the tree starts again counts as the first level.
            let starts = fold
                .as_ref()
                .and_then(|fold| to_node.iter().position(|l| l.same_folder(&fold.top)))
                .map_or(0, |top| top - 1);
            if to_node.len() - 1 - starts >= LEVELS_SHOWN {
                node.expanded = false;
                node.revealed = false;
            }
        }
        if let Some(fold) = fold {
            self.folds.insert(key(root), fold);
        }
    }

    /// The user opened `location` by hand: what's in it has to fit too.
    pub(super) fn opened(&mut self, location: &Location) {
        let path = path_to(location);
        self.focus(&path, path.len());
        // Opened among the folded levels while they showed: fold around it again.
        if let Some(fold) = path.first().and_then(|r| self.folds.get_mut(&key(r))) {
            fold.open = false;
        }
    }

    /// The user closed `location` by hand. Closing the folder the tree starts from goes back up.
    pub(super) fn closed(&mut self, location: &Location) {
        let path = path_to(location);
        let Some(root) = path.first().map(key) else {
            return;
        };
        let was_top = self
            .folds
            .get(&root)
            .is_some_and(|fold| !fold.open && fold.top.same_folder(location));
        if was_top {
            self.folds.remove(&root);
            if let Some(fold) = Fold::new(&path, path.len() - 1) {
                self.folds.insert(root, fold);
            }
        }
        self.drop_closed_folds();
    }

    /// Forgets the folds with a closed folder among their levels: the tree doesn't reach that far.
    pub(super) fn drop_closed_folds(&mut self) {
        let nodes = &self.nodes;
        self.folds.retain(|_, fold| {
            path_to(&fold.above)
                .iter()
                .all(|l| nodes.get(&key(l)).is_some_and(|n| n.expanded))
        });
    }

    /// The levels folded below `root` (or that could be, while the user has them open).
    pub fn fold(&self, root: &Location) -> Option<&Fold> {
        self.folds.get(&key(root))
    }

    /// Shows the levels folded below `root`, or folds them again.
    pub fn toggle_fold(&mut self, root: &Location) {
        if let Some(fold) = self.folds.get_mut(&key(root)) {
            fold.open = !fold.open;
        }
    }

    /// How many rows are drawn between the drive's own row and `location`'s (the folded levels' row
    /// and those saying why a folder can't be read included). `None` if it has no row.
    pub fn rows_before(&self, location: &Location, visibility: &Visibility) -> Option<usize> {
        let path = path_to(location);
        let root = path.first()?;
        let rows = self.rows(root, visibility);
        let at = rows.iter().position(|r| r.location.same_folder(location))?;
        let errors = rows.iter().take(at).filter(|r| r.error.is_some()).count();
        let own = usize::from(self.error(root).is_some()) + usize::from(self.fold(root).is_some());
        Some(at + errors + own)
    }

    /// The arrow of the folder the tree starts again from, and whether it's a link.
    pub(super) fn top_row(&self, fold: &Fold, visibility: &Visibility) -> (Arrow, bool) {
        let is_link = self.nodes.get(&key(&fold.above)).is_some_and(|node| {
            node.folders()
                .iter()
                .any(|e| !e.is_dir() && e.name.eq_ignore_ascii_case(&fold.top.name()))
        });
        (self.arrow(&fold.top, visibility), is_link)
    }
}
