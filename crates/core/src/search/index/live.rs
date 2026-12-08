//! An index kept current (Phase 5 task 5b): the list read from the drive, plus the changes seen
//! since, kept beside it and folded in now and then.
//!
//! The compact list ([`NameIndex`]) can't take changes cheaply: its items are numbered in order
//! and its names packed together. So a [`LiveIndex`] leaves it as read and keeps, beside it:
//!
//! - which of its items are **gone** (an item gone takes everything inside it with it);
//! - which have **new facts** (a file written to: new size and date);
//! - items **added** since, by their path below the drive's root.
//!
//! [`LiveIndex::apply`] works through a [`ChangeBatch`], looking at each path on the disk (never
//! opening a file: only listings and an item's own details), so applying a change twice, or late,
//! gives the same result: what's on the disk now. A folder that appears (or is renamed) is read
//! with everything inside it. Inside Windows' bookkeeping folders nothing is kept, as when
//! building ([`super::build::NOT_READ`]); nothing below a link is either.
//!
//! When the changes pile up, [`LiveIndex::fold`] makes a fresh compact list from both (well under
//! a second for a million items), and the app starts again from that with no changes beside it.
//! A snapshot to search is a cheap clone: the list is shared, only the changes are copied.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use super::batch::{ChangeBatch, Job};
use super::build::{is_inside_not_read, is_not_read_below, seconds};
use super::lookup::{self, Children};
use super::{Facts, IN_ROOT, ItemFlags, ItemId, NameIndex, NameTableBuilder, TooMany};
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};

/// An item added since the list was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    /// Its path below the drive's root (`Docs\new.txt`).
    path: Box<str>,
    facts: Facts,
}

impl Added {
    /// The item at `path` below the drive's root.
    pub(super) fn new(path: &str, facts: Facts) -> Self {
        Self {
            path: path.into(),
            facts,
        }
    }

    /// Its path below the drive's root (`Docs\new.txt`).
    pub fn below(&self) -> &str {
        &self.path
    }

    /// Its name.
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }

    /// Its flags, size and date.
    pub fn facts(&self) -> Facts {
        self.facts
    }

    /// Its full path, on the drive at `root`.
    pub fn path_in(&self, root: &Path) -> PathBuf {
        root.join(&*self.path)
    }

    /// It as a list row.
    pub fn entry(&self) -> Entry {
        self.facts.entry(self.name())
    }
}

/// What changed since the list was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    /// The list's items that are gone (with everything inside them).
    pub gone: HashSet<ItemId>,
    /// The list's items with new facts.
    pub updated: HashMap<ItemId, Facts>,
    /// Items added since, by lowercase path below the root.
    pub added: BTreeMap<String, Added>,
}

/// Where the item at a path is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    /// In the list, under this number.
    Listed(ItemId),
    /// Among the added items (under its lowercase path).
    Added,
}

/// What looking at a path did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// Everything at and below it is now as on the disk.
    Rechecked,
    /// Only the item itself was looked at (or nothing could be done).
    Other,
}

/// A drive's list plus the changes seen since it was read.
#[derive(Clone, Debug)]
pub struct LiveIndex {
    list: Arc<NameIndex>,
    children: Arc<Children>,
    changes: Changes,
}

impl LiveIndex {
    /// `list` with no changes yet. Works out which items each folder holds (a pass over the
    /// list): call it on a background thread.
    pub fn new(list: Arc<NameIndex>) -> Self {
        let children = Arc::new(Children::of_index(&list));
        Self {
            list,
            children,
            changes: Changes::default(),
        }
    }

    /// `list` with the changes saved beside it. Their item numbers are already checked
    /// ([`super::changes_file`]); an added item whose folder isn't kept is left out, as when
    /// folding. As slow as [`Self::new`].
    pub(super) fn with_changes(list: Arc<NameIndex>, saved: Changes) -> Self {
        let mut live = Self::new(list);
        live.changes.gone = saved.gone;
        live.changes.updated = saved.updated;
        // Folders before their contents, so a folder left out takes what's inside with it.
        let mut added: Vec<(String, Added)> = saved.added.into_iter().collect();
        added.sort_by_key(|(key, _)| key.matches('\\').count());
        // Whether each folder looked for so far is kept (many items share one).
        let mut folders: HashMap<String, bool> = HashMap::new();
        for (key, item) in added {
            let kept = match (item.path.rsplit_once('\\'), key.rsplit_once('\\')) {
                (Some((folder, _)), Some((folder_key, _))) => match folders.get(folder_key) {
                    Some(&kept) => kept,
                    None => {
                        let kept = live
                            .spot(folder, folder_key)
                            .is_some_and(|spot| live.facts_at(spot, folder_key).is_dir());
                        folders.insert(folder_key.to_owned(), kept);
                        kept
                    }
                },
                _ => true,
            };
            if kept {
                live.changes.added.insert(key, item);
            }
        }
        live
    }

    /// The changes kept beside the list (for saving).
    pub(super) fn kept(&self) -> &Changes {
        &self.changes
    }

    /// The list as read (or last folded).
    pub fn list(&self) -> &Arc<NameIndex> {
        &self.list
    }

    /// The drive's root (`C:\`).
    pub fn root(&self) -> &Path {
        self.list.root()
    }

    /// How many changes are kept beside the list.
    pub fn changes(&self) -> usize {
        self.changes.gone.len() + self.changes.updated.len() + self.changes.added.len()
    }

    /// Whether the list's item `id` is gone (it, or a folder above it, was removed).
    pub fn is_gone(&self, id: ItemId) -> bool {
        if self.changes.gone.is_empty() {
            return false;
        }
        let mut at = Some(id);
        let mut steps = 0;
        while let Some(item) = at {
            if self.changes.gone.contains(&item) {
                return true;
            }
            // Folders come before their contents, so this ends; the count guards all the same.
            steps += 1;
            if steps > self.list.len() {
                break;
            }
            at = self.list.parent(item);
        }
        false
    }

    /// The list's item `id`'s facts as they are now.
    pub fn facts(&self, id: ItemId) -> Facts {
        self.changes
            .updated
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.list.facts(id))
    }

    /// The items added since the list was read.
    pub fn added(&self) -> impl Iterator<Item = &Added> {
        self.changes.added.values()
    }

    /// The items added since the list was read, each with its lowercase path below the root.
    pub(super) fn added_by_key(&self) -> impl Iterator<Item = (&str, &Added)> {
        self.changes
            .added
            .iter()
            .map(|(key, item)| (key.as_str(), item))
    }

    /// Whether any of the list's items are gone.
    pub(super) fn any_gone(&self) -> bool {
        !self.changes.gone.is_empty()
    }

    /// Whether the list's item `id` itself was removed (not looking at the folders above it).
    pub(super) fn removed_itself(&self, id: ItemId) -> bool {
        self.changes.gone.contains(&id)
    }

    /// Roughly the memory it uses, in bytes.
    pub fn memory_bytes(&self) -> usize {
        let added: usize = self
            .changes
            .added
            .iter()
            .map(|(key, item)| key.len() + item.path.len() + 96)
            .sum();
        self.list.memory_bytes()
            + self.children.memory_bytes()
            + self.changes.gone.len() * 8
            + self.changes.updated.len() * 40
            + added
    }

    /// Brings every path in `batch` up to date with the disk, as read through `fs`. Stops early
    /// once `stop` is set.
    pub fn apply(&mut self, batch: &ChangeBatch, fs: &dyn Fs, stop: &AtomicBool) {
        let mut rechecked: HashSet<String> = HashSet::new();
        for (key, job) in batch.in_order() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            if is_inside_not_read(key) || within_any(&rechecked, key) {
                continue;
            }
            if self.refresh(&job.path, key, job.job, fs, stop) == Outcome::Rechecked {
                rechecked.insert(key.to_owned());
            }
        }
    }

    /// A fresh compact list holding the list and the changes, last matching the drive at
    /// `current_as_of` (now, if the drive was watched throughout; the list's own time otherwise).
    pub fn fold(&self, current_as_of: SystemTime) -> Result<NameIndex, TooMany> {
        let list = &*self.list;
        let mut out = NameIndex::starting(
            list.root.clone(),
            list.volume,
            seconds(current_as_of),
            list.unreadable,
        );
        let mut names = NameTableBuilder::default();
        // Each listed item's new number; `IN_ROOT` for one left out.
        let mut new_ids = vec![IN_ROOT; list.len()];
        for (at, &folder) in list.parents.iter().enumerate() {
            let id = at as ItemId;
            let folder = match folder {
                IN_ROOT => IN_ROOT,
                folder => match new_ids.get(folder as usize) {
                    Some(&new) if new != IN_ROOT => new,
                    // Its folder is gone, so it is too.
                    _ => continue,
                },
            };
            if self.changes.gone.contains(&id) {
                continue;
            }
            new_ids[at] = out.push(&mut names, folder, list.name(id), self.facts(id))?;
        }
        // Added items, folders before their contents (fewer levels first).
        let mut added: Vec<(&String, &Added)> = self.changes.added.iter().collect();
        added.sort_by_key(|(key, _)| key.matches('\\').count());
        let mut added_ids: HashMap<&str, ItemId> = HashMap::with_capacity(added.len());
        for (key, item) in added {
            let folder = match (key.rfind('\\'), item.path.rfind('\\')) {
                (Some(cut_key), Some(cut_path)) => {
                    if let Some(&id) = added_ids.get(&key[..cut_key]) {
                        id
                    } else {
                        match self.find_listed(&item.path[..cut_path]) {
                            Some(listed) if new_ids[listed as usize] != IN_ROOT => {
                                new_ids[listed as usize]
                            }
                            // Its folder isn't kept (never happens: kept as a safeguard).
                            _ => continue,
                        }
                    }
                }
                _ => IN_ROOT,
            };
            let id = out.push(&mut names, folder, item.name(), item.facts)?;
            added_ids.insert(key, id);
        }
        out.finish(names);
        Ok(out)
    }

    /// The list's item at `below`, unless it's gone.
    pub(super) fn find_listed(&self, below: &str) -> Option<ItemId> {
        lookup::find(&self.list, &self.children, Path::new(below), &|id| {
            self.changes.gone.contains(&id)
        })
    }

    /// The facts of the item at `below`, if it's kept.
    pub(super) fn known(&self, below: &str) -> Option<Facts> {
        let key = below.to_lowercase();
        self.spot(below, &key).map(|spot| self.facts_at(spot, &key))
    }

    /// What's kept directly inside the folder at `below` (`""` for the root): names and facts.
    pub(super) fn contents_of(&self, below: &str) -> Vec<(&str, Facts)> {
        let (folder, prefix) = match below {
            "" => (Some(IN_ROOT), String::new()),
            _ => (
                self.find_listed(below),
                format!("{}\\", below.to_lowercase()),
            ),
        };
        let listed = folder
            .into_iter()
            .flat_map(|folder| self.children.of(folder))
            .filter(|id| !self.changes.gone.contains(id))
            .map(|id| (self.list.name(id), self.facts(id)));
        let added = self
            .changes
            .added
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .filter(|(key, _)| !key[prefix.len()..].contains('\\'))
            .map(|(_, item)| (item.name(), item.facts));
        listed.chain(added).collect()
    }

    /// Where the item at `below` (lowercase `key`) is kept, if anywhere.
    fn spot(&self, below: &str, key: &str) -> Option<Spot> {
        if self.changes.added.contains_key(key) {
            return Some(Spot::Added);
        }
        self.find_listed(below).map(Spot::Listed)
    }

    /// The facts of the item kept at `spot`.
    fn facts_at(&self, spot: Spot, key: &str) -> Facts {
        match spot {
            Spot::Listed(id) => self.facts(id),
            Spot::Added => self
                .changes
                .added
                .get(key)
                .map(|item| item.facts)
                .unwrap_or_default(),
        }
    }

    /// Brings the item at `below` (lowercase `key`) up to date with the disk.
    fn refresh(
        &mut self,
        below: &str,
        key: &str,
        job: Job,
        fs: &dyn Fs,
        stop: &AtomicBool,
    ) -> Outcome {
        let entry = match fs.metadata(&self.list.root.join(below)) {
            Ok(entry) if entry.has_exact_name() => entry,
            Ok(_) => return Outcome::Other,
            Err(FsError::NotFound | FsError::NotADirectory) => {
                // Nothing there now, so nothing inside it either.
                self.remove(below, key);
                return Outcome::Rechecked;
            }
            Err(e) => {
                // Can't tell (access denied, in use): keep what's known.
                log::debug!("index: couldn't look at {below}: {e}");
                return Outcome::Other;
            }
        };
        let spot = self.spot(below, key);
        if job == Job::Update
            && let Some(spot) = spot
        {
            let old = self.facts_at(spot, key);
            let new = Facts::of(&entry, old.flags.inherited());
            // A folder that changed kind or hiddenness changes what's inside it: recheck it.
            if old.flags == new.flags || (!old.is_dir() && !new.is_dir()) {
                self.set_facts(spot, key, new);
                return Outcome::Other;
            }
        }
        let inherited = match below.rsplit_once('\\') {
            None => ItemFlags::empty(),
            Some((folder, _)) => {
                let folder_key = folder.to_lowercase();
                match self.spot(folder, &folder_key) {
                    Some(spot) => {
                        let facts = self.facts_at(spot, &folder_key);
                        // Inside a link or a folder that isn't read: nothing is kept.
                        if !facts.is_dir() || is_not_read_below(folder) {
                            return Outcome::Other;
                        }
                        facts.flags.for_contents()
                    }
                    // Its folder isn't known (its own change is late or was lost): look at the
                    // folder instead, which reads this item too.
                    None => return self.refresh(folder, &folder_key, Job::Recheck, fs, stop),
                }
            }
        };
        self.remove(below, key);
        self.add_tree(below, &entry, inherited, fs, stop);
        Outcome::Rechecked
    }

    /// Gives the item kept at `spot` new facts.
    fn set_facts(&mut self, spot: Spot, key: &str, facts: Facts) {
        match spot {
            Spot::Listed(id) if self.list.facts(id) == facts => {
                self.changes.updated.remove(&id);
            }
            Spot::Listed(id) => {
                self.changes.updated.insert(id, facts);
            }
            Spot::Added => {
                if let Some(item) = self.changes.added.get_mut(key) {
                    item.facts = facts;
                }
            }
        }
    }

    /// Forgets the item at `below` (lowercase `key`) and everything inside it.
    fn remove(&mut self, below: &str, key: &str) {
        if let Some(id) = self.find_listed(below) {
            self.changes.gone.insert(id);
            self.changes.updated.remove(&id);
        }
        // Added items inside a listed folder are kept by path too.
        self.changes.added.remove(key);
        let prefix = format!("{key}\\");
        let inside: Vec<String> = self
            .changes
            .added
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, _)| k.clone())
            .collect();
        for k in inside {
            self.changes.added.remove(&k);
        }
    }

    /// Adds the item at `below` (`entry`, inside a folder whose contents get `inherited`) and,
    /// for a folder, everything inside it.
    fn add_tree(
        &mut self,
        below: &str,
        entry: &Entry,
        inherited: ItemFlags,
        fs: &dyn Fs,
        stop: &AtomicBool,
    ) {
        let facts = Facts::of(entry, inherited);
        self.insert(below.to_owned(), facts);
        let online = entry.attributes.online_only;
        if entry.kind != EntryKind::Dir || online || is_not_read_below(below) {
            return;
        }
        let mut folders = vec![(below.to_owned(), facts.flags.for_contents())];
        while let Some((folder, inherited)) = folders.pop() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let children = match fs.read_dir(&self.list.root.join(&folder)) {
                Ok(children) => children,
                Err(e) => {
                    log::debug!("index: couldn't read {folder}: {e}");
                    continue;
                }
            };
            for child in children {
                if !child.has_exact_name() {
                    continue;
                }
                let path = format!("{folder}\\{}", child.name);
                let facts = Facts::of(&child, inherited);
                let online = child.attributes.online_only;
                if child.kind == EntryKind::Dir && !online && !is_not_read_below(&path) {
                    folders.push((path.clone(), facts.flags.for_contents()));
                }
                self.insert(path, facts);
            }
        }
    }

    /// Keeps an added item.
    fn insert(&mut self, below: String, facts: Facts) {
        self.changes
            .added
            .insert(below.to_lowercase(), Added::new(&below, facts));
    }
}

/// Whether `key` is inside one of the folders (lowercase paths) in `folders`.
fn within_any(folders: &HashSet<String>, key: &str) -> bool {
    !folders.is_empty()
        && key
            .match_indices('\\')
            .any(|(cut, _)| folders.contains(&key[..cut]))
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
