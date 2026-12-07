//! Folders opened inside the details list (Phase 4 task 9): a folder's arrow opens it in place,
//! its items shown under it, indented, and so on down, like a tree.
//!
//! [`InlineTree`] remembers which folders are open (by their path relative to the folder listed)
//! and what each held when last listed. It never lists anything itself: the caller lists a folder
//! when [`InlineTree::open`] says so (or when it changes) and hands the result to
//! [`InlineTree::loaded`]. [`InlineTree::rows`] then weaves the open folders' items into the
//! folder's own, each straight after its folder, in the list's sort order; the items carry where
//! they are ([`Entry::within`]), so their paths and identities are their own.
//!
//! The rules:
//! - Closing a folder closes everything opened inside it.
//! - A folder that has gone (renamed, deleted, moved away) is forgotten as soon as the listing it
//!   was in no longer holds it ([`InlineTree::forget_missing`]), so a new item with its old name
//!   never opens by itself.
//! - The show switches apply at every level. A filter does too, and an open folder whose own name
//!   doesn't match still shows when something inside it does, so a match is always seen in its
//!   place.
//!
//! Pure: no Windows calls and no UI.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::Entry;
use crate::filter::NameFilter;
use crate::sort::{FolderBytes, SortOrder};
use crate::visibility::Visibility;

/// What an open folder holds as far as the tree knows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Listing {
    /// Being listed for the first time.
    Loading,
    /// Its items, sorted, each knowing it's inside this folder.
    Ready(Arc<[Entry]>),
}

/// How a folder row's arrow looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    /// Closed: pointing right.
    Closed,
    /// Open, waiting for its first listing.
    Loading,
    /// Open, its items shown under it: pointing down.
    Open,
    /// Open, and nothing in it shows (empty, or everything in it hidden): no arrow.
    Empty,
}

/// The folders open in one list.
#[derive(Clone, Debug, Default)]
pub struct InlineTree {
    /// By path relative to the folder listed (`sub`, `sub\inner`), so a folder's own come right
    /// after it in order.
    open: BTreeMap<PathBuf, Listing>,
}

impl InlineTree {
    /// Whether no folder is open.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Whether the folder at `relative` is open.
    pub fn is_open(&self, relative: &Path) -> bool {
        self.open.contains_key(relative)
    }

    /// The open folders, parents before what's inside them.
    pub fn open_folders(&self) -> impl Iterator<Item = &Path> {
        self.open.keys().map(PathBuf::as_path)
    }

    /// The open folder at `relative`'s items, once listed (each knowing it's inside it).
    pub fn listing(&self, relative: &Path) -> Option<&[Entry]> {
        match self.open.get(relative)? {
            Listing::Ready(items) => Some(items),
            Listing::Loading => None,
        }
    }

    /// How `entry`'s arrow looks, with `visibility`'s show switches (only folders have one).
    pub fn arrow(&self, entry: &Entry, visibility: &Visibility) -> Option<Arrow> {
        if !entry.opens_as_folder() {
            return None;
        }
        Some(match self.open.get(entry.relative_path().as_ref()) {
            None => Arrow::Closed,
            Some(Listing::Loading) => Arrow::Loading,
            Some(Listing::Ready(items)) if items.iter().any(|e| visibility.shows(e)) => Arrow::Open,
            Some(Listing::Ready(_)) => Arrow::Empty,
        })
    }

    /// Opens the folder at `relative`. True if it wasn't open: the caller lists it now.
    pub fn open(&mut self, relative: PathBuf) -> bool {
        if self.open.contains_key(&relative) {
            return false;
        }
        self.open.insert(relative, Listing::Loading);
        true
    }

    /// Closes the folder at `relative`, and everything opened inside it.
    pub fn close(&mut self, relative: &Path) {
        self.open
            .retain(|open, _| open != relative && !open.starts_with(relative));
    }

    /// Closes everything (another folder shows, or the setting was turned off).
    pub fn clear(&mut self) {
        self.open.clear();
    }

    /// Takes a listing of the open folder at `relative`, sorting it in `order` (folders by the
    /// sizes `measured` gives for a relative folder, when sorting by size). Ignored (false)
    /// if it was closed meanwhile. A failed listing closes the folder (the caller says why);
    /// folders opened inside it that it no longer holds are forgotten.
    pub fn loaded<E>(
        &mut self,
        relative: &Path,
        result: Result<Vec<Entry>, E>,
        order: SortOrder,
        measured: impl Fn(&Path) -> FolderBytes,
    ) -> bool {
        let Some(slot) = self.open.get_mut(relative) else {
            return false;
        };
        let Ok(mut items) = result else {
            self.close(relative);
            return true;
        };
        let within: Arc<Path> = Arc::from(relative);
        for item in &mut items {
            item.within = Some(within.clone());
        }
        order.sort_measured(&mut items, &sizes_if_needed(order, relative, &measured));
        *slot = Listing::Ready(items.into());
        self.forget_gone_inside(relative);
        true
    }

    /// Sorts every open folder's items in `order` (the list's sort order changed, or folder
    /// sizes were measured), folders by the sizes `measured` gives when sorting by size.
    pub fn resort(&mut self, order: SortOrder, measured: impl Fn(&Path) -> FolderBytes) {
        for (relative, listing) in &mut self.open {
            if let Listing::Ready(items) = listing {
                let mut sorted = items.to_vec();
                order.sort_measured(&mut sorted, &sizes_if_needed(order, relative, &measured));
                *items = sorted.into();
            }
        }
    }

    /// Forgets open folders that the folder listed (`top`, its items) no longer holds, and
    /// what's open inside them. True if any was forgotten.
    pub fn forget_missing(&mut self, top: &[Entry]) -> bool {
        let before = self.open.len();
        let gone: Vec<PathBuf> = self
            .open
            .keys()
            .filter(|open| open.components().count() == 1)
            .filter(|open| !holds_folder(top, open))
            .cloned()
            .collect();
        for folder in gone {
            self.close(&folder);
        }
        self.open.len() != before
    }

    /// Forgets folders open directly inside `parent` that its listing no longer holds.
    fn forget_gone_inside(&mut self, parent: &Path) {
        let Some(Listing::Ready(items)) = self.open.get(parent) else {
            return;
        };
        let gone: Vec<PathBuf> = self
            .open
            .keys()
            .filter(|open| open.parent() == Some(parent))
            .filter(|open| !holds_folder(items, open))
            .cloned()
            .collect();
        for folder in gone {
            self.close(&folder);
        }
    }

    /// The rows to show: `top` (the folder's items, sorted) that `visibility` shows and the
    /// filter (if any) keeps, each open folder's items straight after it, indented a level. With
    /// no folder open and no filter, `top`'s shown items.
    pub fn rows(
        &self,
        top: &[Entry],
        visibility: &Visibility,
        filter: Option<&NameFilter>,
    ) -> Vec<Entry> {
        let mut out = Vec::with_capacity(top.len());
        let mut keeps = filter.map(|f| f.matcher());
        let mut keep = |name: &str| keeps.as_mut().is_none_or(|keeps| keeps(name));
        self.push_level(top, visibility, &mut keep, &mut out);
        out
    }

    /// Adds `items` (one folder's) and, after each open folder among them, its own. Returns
    /// whether anything was added.
    fn push_level(
        &self,
        items: &[Entry],
        visibility: &Visibility,
        keep: &mut dyn FnMut(&str) -> bool,
        out: &mut Vec<Entry>,
    ) -> bool {
        let mut any = false;
        for item in items.iter().filter(|e| visibility.shows(e)) {
            let at = out.len();
            out.push(item.clone());
            let inside = match self.open.get(item.relative_path().as_ref()) {
                Some(Listing::Ready(own)) if item.opens_as_folder() => {
                    self.push_level(own, visibility, keep, out)
                }
                _ => false,
            };
            if inside || keep(&item.name) {
                any = true;
            } else {
                out.truncate(at);
            }
        }
        any
    }
}

/// Whether `items` (one listing) holds a folder at `open` (a path relative to the folder listed).
/// The measured sizes in the open folder at `relative`, only asked for when `order` uses them.
fn sizes_if_needed(
    order: SortOrder,
    relative: &Path,
    measured: &impl Fn(&Path) -> FolderBytes,
) -> FolderBytes {
    if order.uses_size() {
        measured(relative)
    } else {
        FolderBytes::new()
    }
}

fn holds_folder(items: &[Entry], open: &Path) -> bool {
    items
        .iter()
        .any(|e| e.opens_as_folder() && e.relative_path().as_ref() == open)
}

#[cfg(test)]
#[path = "inline_tree_tests.rs"]
mod tests;
