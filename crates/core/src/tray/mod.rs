//! The collection tray (Phase 6 task 4, mockup Y1): files and folders gathered from several places,
//! to be copied, moved or recycled together. Only where they are is kept (in
//! `%APPDATA%\Shile\tray.json`); gathering never touches the items themselves.
//!
//! - What a click on the shelf takes along: [`Tray::for_copying`], [`Tray::for_moving`],
//!   [`Tray::for_recycling`]. An item already in the folder shown is left out, and one inside a
//!   gathered folder goes with that folder, so nothing is asked for twice.
//! - After every change Shile makes, [`Tray::follow`] keeps up with the items: moved or renamed
//!   ones stay gathered, recycled or deleted ones leave the tray. What the tray's own move moved
//!   then leaves it too ([`Tray::after_move`]); anything skipped or failed stays.
//!
//! Reading the file is forgiving: an unusable item is dropped on its own.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file_ops::{Change, paths};
use crate::json_store::{Document, JsonStore};
use crate::lenient::{lenient, lenient_list};

/// The file format version, written into every file so future versions can migrate.
pub const VERSION: u32 = 1;
/// The most items the tray holds.
pub const MAX_ITEMS: usize = 10_000;

/// The file at one location. Shared between threads (`Send + Sync`).
pub type TrayStore = JsonStore<Tray>;

/// One gathered item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its full path.
    pub path: String,
    /// Whether it's a folder (only for its icon).
    #[serde(default)]
    pub folder: bool,
}

impl Item {
    /// The item at `path`, if it can be gathered: a full path that can be held exactly as text,
    /// not a whole drive or share, nor something in the Recycle Bin (it's restored, not moved).
    pub fn new(path: &Path, folder: bool) -> Option<Self> {
        let usable = path.is_absolute()
            && path.file_name().is_some()
            && !crate::recycle_bin::is_stored_item(path);
        let path = path.to_str().filter(|_| usable)?.to_owned();
        Some(Self { path, folder })
    }

    /// Its full path.
    pub fn path(&self) -> &Path {
        Path::new(&self.path)
    }
}

/// The gathered items, in the order they were added.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Tray {
    items: Vec<Item>,
    /// The items' paths as [`key`] gives them: each is gathered once.
    keys: HashSet<String>,
    version: u32,
    /// Values this version doesn't know (written by a newer Shile), kept and written back.
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Document for Tray {
    const NAME: &'static str = "tray";

    fn before_saving(&mut self) {
        self.version = self.version.max(VERSION);
    }
}

/// A path ready to compare (Windows ignores letter case).
fn key(path: &Path) -> Option<String> {
    path.to_str().map(str::to_lowercase)
}

/// Whether `path` is one of `keys` or anywhere inside one.
fn is_within_any(path: &Path, keys: &HashSet<String>) -> bool {
    path.ancestors()
        .filter_map(key)
        .any(|key| keys.contains(&key))
}

fn is_directly_in(path: &Path, folder: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| paths::same(parent, folder))
}

impl Tray {
    /// The items, in the order they were added.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Whether nothing is gathered.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether the item at `path` is gathered.
    pub fn contains(&self, path: &Path) -> bool {
        !self.is_empty() && key(path).is_some_and(|key| self.keys.contains(&key))
    }

    /// Adds `items` after those there (one that's there already stays where it is). Returns how
    /// many there was no room for.
    pub fn add(&mut self, items: impl IntoIterator<Item = Item>) -> usize {
        let mut no_room = 0;
        for item in items {
            let key = item.path.to_lowercase();
            if self.keys.contains(&key) {
                continue;
            }
            if self.items.len() >= MAX_ITEMS {
                no_room += 1;
                continue;
            }
            self.keys.insert(key);
            self.items.push(item);
        }
        no_room
    }

    /// Takes the items at `paths` out of the tray.
    pub fn take_out<'p>(&mut self, paths: impl IntoIterator<Item = &'p Path>) {
        let gone: HashSet<String> = paths.into_iter().filter_map(key).collect();
        self.keep(|item| !gone.contains(&item.path.to_lowercase()));
    }

    /// Takes everything out.
    pub fn clear(&mut self) {
        self.keep(|_| false);
    }

    /// Every item's path.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|i| i.path().to_path_buf()).collect()
    }

    /// What copying the tray into `dest` copies: everything that isn't in it already.
    pub fn for_copying(&self, dest: &Path) -> Vec<PathBuf> {
        let mut paths = self.paths();
        paths.retain(|path| !is_directly_in(path, dest));
        paths
    }

    /// What moving the tray into `dest` moves: what isn't in it already, and what isn't inside
    /// another item being moved.
    pub fn for_moving(&self, dest: &Path) -> Vec<PathBuf> {
        outermost(self.for_copying(dest))
    }

    /// What recycling the tray recycles: everything that isn't inside another item in it.
    pub fn for_recycling(&self) -> Vec<PathBuf> {
        outermost(self.paths())
    }

    /// Follows what an operation of Shile's own changed, in the order it was done.
    pub fn follow(&mut self, changes: &[Change]) {
        if self.is_empty() {
            return;
        }
        let is_move = |change: &Change| matches!(change, Change::Moved { .. });
        // Moves next to each other are followed as one: names that swapped places are recorded
        // only as where each item went.
        for changes in changes.chunk_by(|a, b| is_move(a) == is_move(b)) {
            if changes.first().is_some_and(is_move) {
                self.moved(changes);
            } else {
                self.gone(changes);
            }
        }
    }

    fn moved(&mut self, moves: &[Change]) {
        let moves: HashMap<String, (&Path, &Path)> = moves
            .iter()
            .filter_map(|change| match change {
                Change::Moved { from, to } => Some((key(from)?, (from.as_path(), to.as_path()))),
                _ => None,
            })
            .collect();
        let mut items = std::mem::take(&mut self.items);
        for item in &mut items {
            let went = item
                .path()
                .ancestors()
                .find_map(|at| moves.get(&key(at)?).copied());
            let now = went.map(|(from, to)| paths::rebased(item.path(), from, to));
            if let Some(now) = now.as_deref().and_then(Path::to_str) {
                item.path = now.to_owned();
            }
        }
        self.keys.clear();
        self.add(items);
    }

    fn gone(&mut self, changes: &[Change]) {
        let gone: HashSet<String> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Recycled { from: path, .. }
                | Change::RecycledUnfound(path)
                | Change::EmptyFolderGone(path)
                | Change::Deleted(path) => key(path),
                _ => None,
            })
            .collect();
        if !gone.is_empty() {
            self.keep(|item| !is_within_any(item.path(), &gone));
        }
    }

    /// The tray's items (`gathered`, as they were) were moved into `dest`, which made `changes`
    /// (already followed): what's there now leaves the tray, with what was there to begin with.
    /// What was skipped or couldn't be moved stays.
    pub fn after_move(&mut self, gathered: &[PathBuf], dest: &Path, changes: &[Change]) {
        let gathered: HashSet<String> = gathered.iter().filter_map(|path| key(path)).collect();
        let arrived: HashSet<String> = changes
            .iter()
            .filter_map(|change| match change {
                // Within: a folder that was merged moved as the items inside it.
                Change::Moved { from, to } if is_within_any(from, &gathered) => key(to),
                _ => None,
            })
            .collect();
        self.keep(|item| {
            let path = item.path();
            let was_there =
                is_directly_in(path, dest) && key(path).is_some_and(|key| gathered.contains(&key));
            !was_there && !is_within_any(path, &arrived)
        });
    }

    fn keep(&mut self, wanted: impl Fn(&Item) -> bool) {
        self.items.retain(wanted);
        self.keys = self.items.iter().map(|i| i.path.to_lowercase()).collect();
    }
}

/// `paths` without those inside another of them.
fn outermost(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let all: HashSet<String> = paths.iter().filter_map(|path| key(path)).collect();
    paths.retain(|path| {
        path.parent()
            .is_none_or(|parent| !is_within_any(parent, &all))
    });
    paths
}

/// The file as written.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient")]
    version: u32,
    #[serde(deserialize_with = "lenient_list")]
    items: Vec<Item>,
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            version: VERSION,
            items: Vec::new(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl From<Stored> for Tray {
    fn from(stored: Stored) -> Self {
        let mut tray = Self {
            version: stored.version,
            unknown: stored.unknown,
            ..Self::default()
        };
        let items = stored.items.into_iter();
        tray.add(items.filter_map(|item| Item::new(item.path(), item.folder)));
        tray
    }
}

impl From<Tray> for Stored {
    fn from(tray: Tray) -> Self {
        Self {
            version: tray.version,
            items: tray.items,
            unknown: tray.unknown,
        }
    }
}

/// The store for `tray.json` in Shile's folder, if Windows says where that is.
pub fn default_store() -> Option<TrayStore> {
    crate::data_folder::app_data_dir().map(TrayStore::in_dir)
}

#[cfg(test)]
mod tests;
