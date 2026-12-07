//! The fake file system's writer: carries out file operations in memory, keeping the same
//! contract as Windows' engine ([`Writer`]): never replaces anything, one result per action.
//!
//! Marks change the item's entry where it is; download notes are kept by path
//! ([`FakeFs::add_download_note`]).
//!
//! Tests can make it fail the way real disks do ([`FakeFs::fail_writes`]: a full disk, a file
//! open in another program), act like Windows picking a free name on a clash
//! ([`FakeFs::rename_on_collision`]), or have no Recycle Bin, as on a network share, where Windows
//! asks and then deletes instead ([`FakeFs::no_recycle_bin`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{FakeFs, State, key, name_key, split_parent};
use crate::entry::Entry;
use std::sync::Arc;

use crate::file_ops::{Action, Binned, Done, Progress, Writer, names, paths};
use crate::fs::FsError;

/// How big a fake shortcut file is (so tests can tell it from a plain new file).
pub const SHORTCUT_SIZE: u64 = 1_000;

/// The writer's settings and its Recycle Bin.
#[derive(Default)]
pub(super) struct WriteState {
    /// Paths where any write fails with this error.
    failures: HashMap<String, FsError>,
    /// Pick a free name on a clash instead of failing.
    rename_on_collision: bool,
    /// Folders (and everything in them) with no Recycle Bin.
    no_bin: HashSet<String>,
    /// What's in the Recycle Bin: id → where it came from, and the item.
    bin: BTreeMap<String, (PathBuf, Tree)>,
    next_bin: u64,
}

/// An item with everything inside it.
#[derive(Clone, Debug)]
struct Tree {
    entry: Entry,
    children: Vec<Tree>,
}

impl FakeFs {
    /// Makes every write that reads, creates or places something in `path` fail with `error`.
    pub fn fail_writes(&self, path: impl AsRef<Path>, error: FsError) -> &Self {
        self.state
            .write()
            .writes
            .failures
            .insert(key(path.as_ref()), error);
        self
    }

    /// Writes work again at `path`.
    pub fn allow_writes(&self, path: impl AsRef<Path>) -> &Self {
        self.state
            .write()
            .writes
            .failures
            .remove(&key(path.as_ref()));
        self
    }

    /// On a clash, pick a free name ("a (2).txt") instead of failing, as Windows' engine does.
    pub fn rename_on_collision(&self, on: bool) -> &Self {
        self.state.write().writes.rename_on_collision = on;
        self
    }

    /// Items in `dir` can't be recycled: they're deleted instead, as Windows does after asking.
    pub fn no_recycle_bin(&self, dir: impl AsRef<Path>) -> &Self {
        self.state.write().writes.no_bin.insert(key(dir.as_ref()));
        self
    }

    /// Whether anything is at `path`.
    pub fn exists(&self, path: impl AsRef<Path>) -> bool {
        let st = self.state.read();
        lookup(&st, path.as_ref()).is_some() || st.dirs.contains_key(&key(path.as_ref()))
    }

    /// What's in the Recycle Bin: each item's id and where it came from, oldest first.
    pub fn recycle_bin(&self) -> Vec<(String, PathBuf)> {
        self.state
            .read()
            .writes
            .bin
            .iter()
            .map(|(id, (from, _))| (id.clone(), from.clone()))
            .collect()
    }

    /// Every path in the file system, sorted (to check that nothing else changed).
    pub fn snapshot(&self) -> Vec<String> {
        let st = self.state.read();
        let mut all: Vec<String> = st
            .dirs
            .iter()
            .flat_map(|(dir, children)| {
                children
                    .values()
                    .map(move |e| format!("{dir}\\{}|{}", e.name.to_lowercase(), e.size))
            })
            .collect();
        all.sort();
        all
    }

    fn apply(&self, action: &Action) -> Result<Done, FsError> {
        let mut st = self.state.write();
        check_failures(&st, action)?;
        let done = |path: &Path| Done::at(path);
        match action {
            Action::Copy { from, to } => {
                let tree = take_copy(&st, from)?;
                place(&mut st, to, tree).map(|p| done(&p))
            }
            Action::Move { from, to } => {
                if paths::is_within(to, from) {
                    return Err(FsError::Other("a folder can't go into itself".to_owned()));
                }
                let tree = take_copy(&st, from)?;
                let target = free_target(&st, to, tree.entry.is_dir())?;
                has_parent(&st, &target)?;
                remove(&mut st, from);
                place(&mut st, &target, tree).map(|p| done(&p))
            }
            Action::Rename { from, to } => {
                let tree = take_copy(&st, from)?;
                let target = if paths::same(from, to) {
                    to.clone()
                } else {
                    free_target(&st, to, tree.entry.is_dir())?
                };
                has_parent(&st, &target)?;
                remove(&mut st, from);
                place(&mut st, &target, tree).map(|p| done(&p))
            }
            Action::NewFolder { at } => {
                let tree = Tree {
                    entry: Entry::dir(""),
                    children: Vec::new(),
                };
                place(&mut st, at, tree).map(|p| done(&p))
            }
            Action::NewFile { at } => {
                let tree = Tree {
                    entry: Entry::file("", 0),
                    children: Vec::new(),
                };
                place(&mut st, at, tree).map(|p| done(&p))
            }
            Action::NewShortcut { at, leads_to } => {
                // It must lead somewhere that's there; the item itself is only read.
                if lookup(&st, leads_to).is_none() && !st.dirs.contains_key(&key(leads_to)) {
                    return Err(FsError::NotFound);
                }
                let tree = Tree {
                    entry: Entry::file("", SHORTCUT_SIZE),
                    children: Vec::new(),
                };
                place(&mut st, at, tree).map(|p| done(&p))
            }
            Action::Recycle { item } => {
                let tree = take_copy(&st, item)?;
                remove(&mut st, item);
                let item_key = key(item);
                let has_bin = !st.writes.no_bin.iter().any(|dir| {
                    let inside = if dir.ends_with('\\') {
                        dir.clone()
                    } else {
                        format!("{dir}\\")
                    };
                    item_key == *dir || item_key.starts_with(&inside)
                });
                if !has_bin {
                    return Ok(done(item));
                }
                st.writes.next_bin += 1;
                let id = format!("bin:{}", st.writes.next_bin);
                st.writes.bin.insert(id.clone(), (item.clone(), tree));
                Ok(Done {
                    path: item.clone(),
                    bin: Binned::Id(id),
                })
            }
            Action::Delete { item } => {
                take_copy(&st, item)?;
                remove(&mut st, item);
                Ok(done(item))
            }
            Action::Restore { bin_id, to } => {
                let (_, tree) = st
                    .writes
                    .bin
                    .get(bin_id)
                    .cloned()
                    .ok_or(FsError::NotFound)?;
                let placed = place(&mut st, to, tree)?;
                st.writes.bin.remove(bin_id);
                Ok(done(&placed))
            }
            Action::SetMark { item, mark, on } => {
                let entry = lookup_mut(&mut st, item).ok_or(FsError::NotFound)?;
                entry.attributes = mark.set(entry.attributes, *on);
                Ok(done(item))
            }
            Action::Unblock { item, .. } => {
                if lookup(&st, item).is_none() {
                    return Err(FsError::NotFound);
                }
                st.notes.remove(&key(item)).ok_or(FsError::NotFound)?;
                Ok(done(item))
            }
            Action::Block { item, note } => {
                if lookup(&st, item).is_none() {
                    return Err(FsError::NotFound);
                }
                // Never replaces a note that's there.
                if st.notes.contains_key(&key(item)) {
                    return Err(FsError::AlreadyExists);
                }
                st.notes.insert(key(item), note.clone());
                Ok(done(item))
            }
            Action::Purge { bin_id } => {
                // A failure set for the item's id (it has no path of its own here).
                if let Some(error) = st.writes.failures.get(&key(Path::new(bin_id))) {
                    return Err(error.clone());
                }
                st.writes.bin.remove(bin_id).ok_or(FsError::NotFound)?;
                Ok(done(Path::new(bin_id)))
            }
        }
    }
}

impl Writer for FakeFs {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        let total = actions.len() as u64;
        let mut results = Vec::with_capacity(actions.len());
        for (n, action) in actions.iter().enumerate() {
            if progress.stopped() {
                results.push(Err(FsError::Cancelled));
                continue;
            }
            if let Some(path) = action.source().or(action.target()).or(action.in_place()) {
                progress.item(path);
            }
            results.push(self.apply(action));
            progress.amount(n as u64 + 1, total);
        }
        results
    }
}

/// A failure set for any path this action reads, creates, or creates something in.
fn check_failures(st: &State, action: &Action) -> Result<(), FsError> {
    let target_dir = action.target().and_then(Path::parent);
    [
        action.source(),
        action.target(),
        target_dir,
        action.in_place(),
    ]
    .into_iter()
    .flatten()
    .find_map(|p| st.writes.failures.get(&key(p)).cloned())
    .map_or(Ok(()), Err)
}

fn lookup<'a>(st: &'a State, path: &Path) -> Option<&'a Entry> {
    let (parent, name) = split_parent(path)?;
    st.dirs.get(&parent)?.get(&name_key(&name))
}

fn lookup_mut<'a>(st: &'a mut State, path: &Path) -> Option<&'a mut Entry> {
    let (parent, name) = split_parent(path)?;
    st.dirs.get_mut(&parent)?.get_mut(&name_key(&name))
}

/// A full copy of the item at `path` and everything in it.
fn take_copy(st: &State, path: &Path) -> Result<Tree, FsError> {
    let entry = lookup(st, path).cloned().ok_or(FsError::NotFound)?;
    let children = match st.dirs.get(&key(path)) {
        Some(items) if entry.is_dir() => items
            .values()
            .filter_map(|child| take_copy(st, &child.path_in(path)).ok())
            .collect(),
        _ => Vec::new(),
    };
    Ok(Tree { entry, children })
}

/// Removes the item at `path` and everything in it.
fn remove(st: &mut State, path: &Path) {
    if let Some(items) = st.dirs.remove(&key(path)) {
        for child in items.values() {
            remove(st, &child.path_in(path));
        }
    }
    if let Some((parent, name)) = split_parent(path)
        && let Some(items) = st.dirs.get_mut(&parent)
    {
        items.remove(&name_key(&name));
    }
}

/// `to`, or (if the writer picks free names) the first free "keep both" name for it. Fails with
/// [`FsError::AlreadyExists`] when `to` is taken otherwise.
fn free_target(st: &State, to: &Path, is_dir: bool) -> Result<PathBuf, FsError> {
    let taken = |p: &Path| lookup(st, p).is_some();
    if !taken(to) {
        return Ok(to.to_path_buf());
    }
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(FsError::AlreadyExists);
    };
    if !st.writes.rename_on_collision {
        return Err(FsError::AlreadyExists);
    }
    names::free_numbered(name, is_dir, |n| taken(&dir.join(n)))
        .map(|n| dir.join(n))
        .ok_or(FsError::AlreadyExists)
}

/// Fails with [`FsError::NotFound`] unless the folder `target` goes in exists.
fn has_parent(st: &State, target: &Path) -> Result<(), FsError> {
    let (parent, _) = split_parent(target).ok_or(FsError::NotFound)?;
    if st.dirs.contains_key(&parent) {
        Ok(())
    } else {
        Err(FsError::NotFound)
    }
}

/// Puts `tree` at `to` (or a free name, see [`free_target`]); its folder must exist. Returns
/// where it went.
fn place(st: &mut State, to: &Path, tree: Tree) -> Result<PathBuf, FsError> {
    let target = free_target(st, to, tree.entry.is_dir())?;
    has_parent(st, &target)?;
    let (parent, name) = split_parent(&target).ok_or(FsError::NotFound)?;
    insert(st, &target, &parent, name.as_os_str(), tree);
    Ok(target)
}

fn insert(st: &mut State, path: &Path, parent: &str, name: &OsStr, tree: Tree) {
    let entry = tree.entry.with_os_name(name.to_os_string());
    let is_dir = entry.is_dir();
    if let Some(items) = st.dirs.get_mut(parent) {
        items.insert(name_key(name), entry);
    }
    if is_dir {
        let here = key(path);
        st.dirs.entry(here.clone()).or_default();
        for child in tree.children {
            let child_name = child.entry.real_name().into_owned();
            insert(st, &path.join(&child_name), &here, &child_name, child);
        }
    }
}
