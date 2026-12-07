//! An archive's items as folders. An archive only holds a flat list of paths, written by any program
//! on any system, so they can't be trusted: one may try to climb out (`..\..\Windows`), start at a
//! drive, or hold names Windows can't. [`Tree::build`] gives every item one safe place
//! ([`Tree::placed`]), which browsing shows and extracting uses, so what's seen is what's got.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::entry::Entry;
use crate::file_ops::names;

/// The most folders an item may be in, one inside the other. Real archives never come near it; one
/// made to do harm could hold tens of thousands.
const MAX_DEPTH: usize = 500;

/// One item as the archive lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its path, exactly as written in the archive.
    pub path: String,
    pub folder: bool,
    /// Unpacked size in bytes.
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Where one of an archive's items is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Its path inside the archive, made of names Windows can hold.
    pub path: PathBuf,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// An archive's items, folder by folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    /// Each folder's items, by the folder's path in small letters (the top is empty).
    folders: HashMap<PathBuf, Vec<Entry>>,
    /// Where each listed item is, in the order listed; `None` for one left out because its path
    /// isn't safe.
    placed: Vec<Option<Placed>>,
    files: usize,
    bytes: u64,
}

impl Item {
    fn at(&self, path: PathBuf) -> Placed {
        Placed {
            path,
            folder: self.folder,
            size: self.size,
            modified: self.modified,
        }
    }
}

impl Tree {
    /// Arranges `items`. Folders only mentioned in a file's path are there too.
    pub fn build(items: &[Item]) -> Self {
        let mut tree = Self::default();
        tree.folders.insert(PathBuf::new(), Vec::new());
        // Every name in use, in small letters, and which of them are folders.
        let mut taken: HashSet<PathBuf> = HashSet::new();
        // Where each folder of the archive is, by its path in small letters: spelled as it was
        // first ("docs" goes into "Docs"), or elsewhere if a file already had its name.
        let mut known: HashMap<PathBuf, PathBuf> = HashMap::new();
        // Folders first, so a file never takes the name of a folder listed after it.
        let mut placed = vec![None; items.len()];
        let order = (0..items.len())
            .filter(|&i| items[i].folder)
            .chain((0..items.len()).filter(|&i| !items[i].folder));
        for i in order {
            let item = &items[i];
            let Some(mut parts) = clean(&item.path) else {
                continue;
            };
            let name = if item.folder { None } else { parts.pop() };
            let Some(parent) = tree.folder(&parts, &mut taken, &mut known) else {
                continue;
            };
            let Some(name) = name else {
                // The folder's own date, now that it has an entry.
                tree.date(&parent, item.modified);
                placed[i] = Some(item.at(parent));
                continue;
            };
            let Some(path) = free(&parent, &name, &mut taken) else {
                continue;
            };
            let mut entry = Entry::file(file_name(&path), item.size);
            entry.modified = item.modified;
            tree.folders.entry(lower(&parent)).or_default().push(entry);
            tree.files += 1;
            tree.bytes = tree.bytes.saturating_add(item.size);
            placed[i] = Some(item.at(path));
        }
        tree.placed = placed;
        tree
    }

    /// The items directly in the folder `inner` (empty: the top). `None` if there's no such folder.
    pub fn list(&self, inner: &Path) -> Option<&[Entry]> {
        self.folders.get(&lower(inner)).map(Vec::as_slice)
    }

    /// The item at `inner` (not the top).
    pub fn find(&self, inner: &Path) -> Option<&Entry> {
        let name = inner.file_name()?;
        self.list(inner.parent()?)?
            .iter()
            .find(|e| lower(Path::new(&e.name)) == lower(Path::new(name)))
    }

    /// Where each of the archive's items is, in the order it lists them.
    pub fn placed(&self) -> &[Option<Placed>] {
        &self.placed
    }

    /// How many folders it holds.
    pub fn folders(&self) -> usize {
        // The top isn't one of them.
        self.folders.len().saturating_sub(1)
    }

    /// How many files it holds.
    pub fn files(&self) -> usize {
        self.files
    }

    /// Their size, unpacked.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Finds or makes the folder at `parts`; returns its path as shown.
    fn folder(
        &mut self,
        parts: &[String],
        taken: &mut HashSet<PathBuf>,
        known: &mut HashMap<PathBuf, PathBuf>,
    ) -> Option<PathBuf> {
        let mut at = PathBuf::new();
        for part in parts {
            let asked = lower(&at.join(part));
            if let Some(there) = known.get(&asked) {
                at = there.clone();
                continue;
            }
            let path = free(&at, part, taken)?;
            let key = lower(&path);
            known.insert(asked, path.clone());
            known.insert(key.clone(), path.clone());
            self.folders
                .entry(lower(&at))
                .or_default()
                .push(Entry::dir(file_name(&path)));
            self.folders.insert(key, Vec::new());
            at = path;
        }
        Some(at)
    }

    fn date(&mut self, folder: &Path, modified: Option<SystemTime>) {
        let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
            return;
        };
        let name = lower(Path::new(name));
        if let Some(entry) = self
            .folders
            .get_mut(&lower(parent))
            .and_then(|items| items.iter_mut().find(|e| lower(Path::new(&e.name)) == name))
        {
            entry.modified = modified;
        }
    }
}

pub(super) fn lower(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}

pub(super) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The first free path for `name` in `folder` ("notes (2).txt" if it's taken), marked as taken.
pub(super) fn free(folder: &Path, name: &str, taken: &mut HashSet<PathBuf>) -> Option<PathBuf> {
    let first = folder.join(name);
    if taken.insert(lower(&first)) {
        return Some(first);
    }
    // Room for the number.
    let name = shortened(name, names::MAX_LEN - " (9999)".len());
    (2..10_000).find_map(|n| {
        let path = folder.join(names::numbered(OsStr::new(&name), false, n));
        taken.insert(lower(&path)).then_some(path)
    })
}

/// `name` in at most `most` UTF-16 units: cut before its extension, which says what it opens with.
fn shortened(name: &str, most: usize) -> String {
    let units = |text: &str| text.encode_utf16().count();
    if units(name) <= most {
        return name.to_owned();
    }
    let (mut stem, mut ending) = name.split_at(names::stem_len(name, false));
    // A dot early in a long name isn't an extension's.
    if units(ending) > 32 {
        (stem, ending) = (name, "");
    }
    let mut out = stem.to_owned();
    while units(&out) + units(ending) > most {
        out.pop();
    }
    out + ending
}

/// `path` as plain folder and file names Windows can hold. `None` if it's empty, climbs out of the
/// archive or is absurdly deep.
fn clean(path: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            name => parts.push(windows_name(name)),
        }
    }
    (1..=MAX_DEPTH).contains(&parts.len()).then_some(parts)
}

/// `name`, with whatever Windows won't take written as `_`.
pub(super) fn windows_name(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| {
            if c < ' ' || r#":*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut out = shortened(&out, names::MAX_LEN);
    let kept = out.trim_end_matches([' ', '.']).len();
    if kept < out.len() {
        out.truncate(kept);
        out.push('_');
    }
    if names::check(&out).is_err() {
        out.insert(0, '_');
    }
    out
}
