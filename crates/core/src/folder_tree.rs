//! The sidebar's folder tree (Phase 1 task 19): which folders are open, what's inside them, and
//! the rows to draw. Pure state: the app lists folders in the background and hands the results in.
//!
//! - **Expanding** a folder asks for its listing once ([`FolderTree::toggle`] says which folder to
//!   list); later the known children are shown straight away. Collapsing and expanding again
//!   re-reads it, so a stale list is one click from fresh.
//! - **Revealing** the current folder opens every folder above it. Folders opened this way close
//!   again when the user moves elsewhere, unless the user opened or closed them by hand, so the
//!   tree doesn't keep growing as the user browses.
//! - Any listing the app happens to read (the folder on screen, say) can refresh the tree through
//!   [`FolderTree::listing_seen`], which keeps it current without listing twice.
//!
//! - **Folding**: deep down, the levels in between become one row ([`fold`]).
//!
//! Only folders (and links to folders) are kept. Which ones show follows the [`Visibility`]
//! switches, so hidden folders show in the tree exactly when they show in the list.

mod fold;

use std::collections::HashMap;

use crate::sort::natural_cmp;
use crate::{Entry, FsError, Location, Visibility};

pub use fold::Fold;

/// What's known about a folder's subfolders.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Children {
    /// Not listed yet.
    Unknown,
    /// Being listed.
    Loading,
    /// Listed: its subfolders, in natural name order.
    Loaded(Vec<Entry>),
    /// The listing failed.
    Failed(FsError),
}

#[derive(Clone, Debug)]
struct Node {
    location: Location,
    children: Children,
    expanded: bool,
    /// Expanded only to reveal the current folder (closes again when the user moves away).
    revealed: bool,
}

impl Node {
    fn new(location: &Location) -> Self {
        Self {
            location: location.clone(),
            children: Children::Unknown,
            expanded: false,
            revealed: false,
        }
    }

    /// Its subfolders, as far as they're known.
    fn folders(&self) -> &[Entry] {
        match &self.children {
            Children::Loaded(folders) => folders,
            _ => &[],
        }
    }
}

/// How a folder's arrow looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrow {
    /// Closed; it may have subfolders (not known until it's opened).
    Closed,
    /// Open, its subfolders shown below.
    Open,
    /// Open, its subfolders still being read.
    Loading,
    /// Known to have no subfolders (that show): no arrow.
    None,
}

/// One row of the tree below a root, in drawing order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    /// The folder.
    pub location: Location,
    /// Its name.
    pub name: String,
    /// How deep it is: 1 for a root's own subfolders.
    pub depth: usize,
    /// Its arrow.
    pub arrow: Arrow,
    /// A link (junction or symbolic link) to a folder rather than a folder.
    pub is_link: bool,
    /// Why its subfolders couldn't be read, when it's open and the listing failed.
    pub error: Option<FsError>,
}

/// The tree's state for every folder it has seen.
#[derive(Clone, Debug, Default)]
pub struct FolderTree {
    nodes: HashMap<String, Node>,
    /// What is folded on each drive, by its root.
    folds: HashMap<String, Fold>,
}

/// Windows names ignore case, so the tree does too.
fn key(location: &Location) -> String {
    location.to_string().to_lowercase()
}

/// The folders from `location`'s root down to it, itself last.
fn path_to(location: &Location) -> Vec<Location> {
    let up = std::iter::successors(Some(location.clone()), Location::parent);
    let mut path: Vec<Location> = up.collect();
    path.reverse();
    path
}

impl FolderTree {
    /// An empty tree: every folder closed and unread.
    pub fn new() -> Self {
        Self::default()
    }

    fn node(&mut self, location: &Location) -> &mut Node {
        self.nodes
            .entry(key(location))
            .or_insert_with(|| Node::new(location))
    }

    /// Opens a closed folder or closes an open one (by hand, so revealing won't undo it). Returns
    /// the folder when it needs listing; the caller lists it and calls [`FolderTree::loaded`].
    pub fn toggle(&mut self, location: &Location) -> Option<Location> {
        let node = self.node(location);
        node.revealed = false;
        node.expanded = !node.expanded;
        if !node.expanded {
            self.closed(location);
            return None;
        }
        self.opened(location);
        let node = self.node(location);
        // Opening again re-reads, so a stale list is one click from fresh; what's known stays
        // on screen meanwhile.
        match node.children {
            Children::Loading => None,
            Children::Unknown | Children::Failed(_) => {
                node.children = Children::Loading;
                Some(location.clone())
            }
            Children::Loaded(_) => Some(location.clone()),
        }
    }

    /// Whether `location` is open.
    pub fn is_expanded(&self, location: &Location) -> bool {
        self.nodes.get(&key(location)).is_some_and(|n| n.expanded)
    }

    /// Opens every folder above `current`, from its root down (not `current` itself), and closes
    /// the folders an earlier reveal opened that aren't above `current`. Returns the folders that
    /// need listing, top first.
    pub fn reveal(&mut self, current: &Location) -> Vec<Location> {
        let path = path_to(current);
        let deepest = path.len() - 1;
        let above: Vec<Location> = path.iter().take(deepest).cloned().collect();
        let keep: Vec<String> = above.iter().map(key).collect();
        self.close_revealed_except(&keep);
        let mut to_list = Vec::new();
        for location in above {
            let node = self.node(&location);
            if node.expanded {
                continue;
            }
            node.expanded = true;
            node.revealed = true;
            if matches!(node.children, Children::Unknown | Children::Failed(_)) {
                node.children = Children::Loading;
                to_list.push(location);
            }
        }
        self.focus(&path, deepest);
        self.drop_closed_folds();
        to_list
    }

    /// Closes every folder a reveal opened (the current folder isn't in the tree any more).
    pub fn forget_reveal(&mut self) {
        self.close_revealed_except(&[]);
        self.drop_closed_folds();
    }

    fn close_revealed_except(&mut self, keep: &[String]) {
        for (k, node) in &mut self.nodes {
            if node.revealed && !keep.contains(k) {
                node.revealed = false;
                node.expanded = false;
            }
        }
    }

    /// Takes the result of listing `location`.
    pub fn loaded(&mut self, location: &Location, result: Result<Vec<Entry>, FsError>) {
        self.node(location).children = match result {
            Ok(entries) => Children::Loaded(folders_of(entries)),
            Err(e) => Children::Failed(e),
        };
    }

    /// Takes a complete listing of `location` read for some other reason (the folder on screen).
    /// Only folders the tree already knows are updated, and only their subfolders are copied, so
    /// this is cheap to call after every listing. Returns whether anything changed.
    pub fn listing_seen(&mut self, location: &Location, entries: &[Entry]) -> bool {
        let Some(node) = self.nodes.get_mut(&key(location)) else {
            return false;
        };
        let folders = folders_of(
            entries
                .iter()
                .filter(|e| e.opens_as_folder())
                .cloned()
                .collect(),
        );
        if matches!(&node.children, Children::Loaded(known) if *known == folders) {
            return false;
        }
        node.children = Children::Loaded(folders);
        true
    }

    /// The arrow for `location` itself (used for roots, which are drawn by the caller).
    pub fn arrow(&self, location: &Location, visibility: &Visibility) -> Arrow {
        match self.nodes.get(&key(location)) {
            None => Arrow::Closed,
            Some(node) => arrow_of(node, visibility),
        }
    }

    /// Why `location`'s subfolders couldn't be read, when it's open and the listing failed.
    pub fn error(&self, location: &Location) -> Option<FsError> {
        let node = self.nodes.get(&key(location))?;
        match &node.children {
            Children::Failed(e) if node.expanded => Some(e.clone()),
            _ => None,
        }
    }

    /// The rows below `root` while it's open, in drawing order: each open folder's subfolders
    /// directly under it. With levels folded, only the folder the tree starts again from and what's
    /// below it.
    pub fn rows(&self, root: &Location, visibility: &Visibility) -> Vec<TreeRow> {
        let mut out = Vec::new();
        if let Some(fold) = self.fold(root).filter(|fold| !fold.open) {
            let (arrow, is_link) = self.top_row(fold, visibility);
            out.push(TreeRow {
                location: fold.top.clone(),
                name: fold.top.name(),
                depth: 1,
                arrow: arrow.clone(),
                is_link,
                error: self.error(&fold.top),
            });
            if arrow == Arrow::Open {
                self.push_rows(&fold.top, 2, visibility, &mut out);
            }
            return out;
        }
        self.push_rows(root, 1, visibility, &mut out);
        out
    }

    fn push_rows(
        &self,
        parent: &Location,
        depth: usize,
        visibility: &Visibility,
        out: &mut Vec<TreeRow>,
    ) {
        let Some(node) = self.nodes.get(&key(parent)) else {
            return;
        };
        let Children::Loaded(children) = &node.children else {
            return;
        };
        if !node.expanded {
            return;
        }
        for entry in children.iter().filter(|e| visibility.shows(e)) {
            let Some(location) = entry.location_in(parent) else {
                continue;
            };
            let child = self.nodes.get(&key(&location));
            let arrow = child.map_or(Arrow::Closed, |n| arrow_of(n, visibility));
            let error = self.error(&location);
            out.push(TreeRow {
                location: location.clone(),
                name: entry.name.clone(),
                depth,
                arrow: arrow.clone(),
                is_link: !entry.is_dir(),
                error,
            });
            if arrow == Arrow::Open {
                self.push_rows(&location, depth + 1, visibility, out);
            }
        }
    }
}

fn arrow_of(node: &Node, visibility: &Visibility) -> Arrow {
    if !node.expanded {
        return match &node.children {
            Children::Loaded(children) if !children.iter().any(|e| visibility.shows(e)) => {
                Arrow::None
            }
            _ => Arrow::Closed,
        };
    }
    match &node.children {
        Children::Unknown | Children::Loading => Arrow::Loading,
        Children::Failed(_) => Arrow::Open,
        Children::Loaded(children) if children.iter().any(|e| visibility.shows(e)) => Arrow::Open,
        Children::Loaded(_) => Arrow::None,
    }
}

/// The folders (and links to folders) of a listing, in natural name order. Also used by the
/// breadcrumb's folder lists.
pub fn folders_of(entries: Vec<Entry>) -> Vec<Entry> {
    let mut folders: Vec<Entry> = entries.into_iter().filter(Entry::opens_as_folder).collect();
    folders.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    folders
}

#[cfg(test)]
#[path = "folder_tree_tests.rs"]
mod tests;
