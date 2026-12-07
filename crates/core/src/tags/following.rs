//! Keeping tags on their items as these are moved, renamed, binned, restored and deleted: by Shile
//! ([`Tags::follow`], from the engine's own record) or by other programs ([`Tags::checked`], from
//! a look at the disk).

use std::path::Path;

use super::{Item, Items, MAX_BINNED, Tags, key};
use crate::file_ops::{Change, paths};

/// What was found when a tagged item was looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// There, with what Windows knows it by (if its drive can say).
    Here(Option<String>),
    /// Not there, but found by its id at this path.
    Moved(String),
    /// Nowhere to be found.
    Missing,
}

/// One item looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The path and id it had when the look started.
    pub path: String,
    pub id: Option<String>,
    pub found: Found,
}

/// What every key inside the folder with this `key` starts with.
pub(super) fn inside(key: &str) -> String {
    format!("{}\\", key.trim_end_matches('\\'))
}

/// Takes the item at `path` out of `items`, and everything inside it.
fn take(items: &mut Items, path: &str) -> Vec<Item> {
    let at = key(path);
    let start = inside(&at);
    let mut keys: Vec<String> = items
        .range(start.clone()..)
        .map(|(key, _)| key)
        .take_while(|key| key.starts_with(&start))
        .cloned()
        .collect();
    keys.push(at);
    keys.iter().filter_map(|key| items.remove(key)).collect()
}

fn put(items: &mut Items, taken: Vec<Item>) {
    items.extend(taken.into_iter().map(|item| (key(&item.path), item)));
}

/// `path` (at or inside `from`) as it is now that `from` is at `to`.
fn rebased(path: &str, from: &str, to: &str) -> String {
    paths::rebased(Path::new(path), Path::new(from), Path::new(to))
        .to_string_lossy()
        .into_owned()
}

impl Tags {
    /// Follows what an operation of Shile's own changed, in the order it was done.
    pub fn follow(&mut self, changes: &[Change]) {
        if self.items.is_empty() && self.binned.is_empty() {
            return;
        }
        let mut at = 0;
        while let Some(change) = changes.get(at) {
            at += 1;
            match change {
                Change::Moved { .. } => {
                    // Moves next to each other are followed as one: names that swapped places
                    // are recorded only as where each item went.
                    let more = changes[at..]
                        .iter()
                        .take_while(|c| matches!(c, Change::Moved { .. }))
                        .count();
                    self.moved(&changes[at - 1..at + more]);
                    at += more;
                }
                Change::Recycled { from: path, .. }
                | Change::RecycledUnfound(path)
                | Change::EmptyFolderGone(path) => self.recycled(path),
                Change::Restored(path) => {
                    if let Some(path) = path.to_str() {
                        let back = take(&mut self.binned, path);
                        put(&mut self.items, back);
                    }
                }
                Change::Deleted(path) => {
                    if let Some(path) = path.to_str() {
                        take(&mut self.items, path);
                    }
                }
                Change::Created(_)
                | Change::Holder(_)
                | Change::Marked { .. }
                | Change::Unblocked { .. }
                | Change::Reblocked { .. } => {}
            }
        }
    }

    fn moved(&mut self, moves: &[Change]) {
        let mut arriving = Vec::new();
        for change in moves {
            let Change::Moved { from, to } = change else {
                continue;
            };
            // A path that isn't text holds nothing tagged; moved to one, the tags can't follow.
            let Some((from, to)) = from.to_str().zip(to.to_str()) else {
                continue;
            };
            for mut item in take(&mut self.items, from) {
                item.path = rebased(&item.path, from, to);
                item.missing = false;
                arriving.push(item);
            }
        }
        put(&mut self.items, arriving);
    }

    fn recycled(&mut self, path: &Path) {
        let Some(path) = path.to_str() else {
            return;
        };
        let gone = take(&mut self.items, path);
        put(&mut self.binned, gone);
        while self.binned.len() > MAX_BINNED {
            self.binned.pop_first();
        }
    }

    /// Takes in a look at the disk: which items are there, moved by another program, or missing.
    /// Anything that changed here since the look started is left alone.
    pub fn checked(&mut self, looks: &[Checked]) {
        let mut arriving: Vec<Item> = Vec::new();
        for look in looks {
            let at = key(&look.path);
            let Some(item) = self.items.get_mut(&at).filter(|i| i.id == look.id) else {
                continue;
            };
            match &look.found {
                Found::Here(id) => {
                    item.missing = false;
                    if id.is_some() {
                        item.id.clone_from(id);
                    }
                }
                Found::Missing => item.missing = true,
                Found::Moved(to) => {
                    if let Some(mut item) = self.items.remove(&at) {
                        item.path.clone_from(to);
                        item.missing = false;
                        arriving.push(item);
                    }
                }
            }
        }
        for item in arriving {
            let at = key(&item.path);
            match self.items.get_mut(&at) {
                // Tagged under its new name already: both count.
                Some(there) => there.tags = there.tags.or(item.tags),
                None => {
                    self.items.insert(at, item);
                }
            }
        }
    }
}
