//! Which of an archive's items to extract, and where each one goes ([`pick`]). Plain logic: the
//! places come from the archive's [`Tree`], so they can't climb out of the folder unpacked into.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use super::tree::{Tree, file_name, free, lower, windows_name};

/// What to extract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Everything in the archive.
    All,
    /// These items (places inside the archive), folders with everything in them. Each arrives
    /// under its own name, without the folders it's in.
    Items(Vec<PathBuf>),
}

/// One file to unpack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    /// Which of the archive's items it is (its position in [`Tree::placed`]).
    pub item: usize,
    /// Where it goes, under the folder unpacked into.
    pub to: PathBuf,
    /// Exactly how big the archive says it is.
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// What to unpack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    /// The folders to make, each after the one it's in.
    pub folders: Vec<PathBuf>,
    pub files: Vec<PickedFile>,
    /// The files' size together.
    pub bytes: u64,
    /// The names at the top, in order: what arrives in the folder extracted into.
    pub top: Vec<String>,
}

/// Picks `wanted` out of `tree`, all of it inside a folder called `into` if given. An archive
/// holding nothing but a folder of that name already isn't wrapped in another ("Holiday\Holiday").
pub fn pick(tree: &Tree, wanted: &Wanted, into: Option<&str>) -> Picked {
    let into = into.map(windows_name);
    let base = match (&into, wanted) {
        (Some(name), Wanted::All) if holds_only(tree, name) => PathBuf::new(),
        (Some(name), _) => PathBuf::from(name),
        (None, _) => PathBuf::new(),
    };
    let chosen = match wanted {
        Wanted::All => None,
        Wanted::Items(items) => Some(arrivals(items)),
    };
    let mut picked = Picked::default();
    let mut made: HashSet<PathBuf> = HashSet::new();
    for (item, placed) in tree.placed().iter().enumerate() {
        let Some(placed) = placed else { continue };
        let inside = match &chosen {
            None => placed.path.clone(),
            Some(chosen) => match arrives_at(&placed.path, chosen) {
                Some(path) => path,
                None => continue,
            },
        };
        let to = base.join(inside);
        if placed.folder {
            picked.make(&to, &mut made);
            continue;
        }
        if let Some(parent) = to.parent() {
            picked.make(parent, &mut made);
        }
        picked.note_top(&to, &mut made);
        picked.bytes = picked.bytes.saturating_add(placed.size);
        picked.files.push(PickedFile {
            item,
            to,
            size: placed.size,
            modified: placed.modified,
        });
    }
    picked
}

impl Picked {
    /// Nothing to extract.
    pub fn is_empty(&self) -> bool {
        self.top.is_empty()
    }

    /// Adds `folder` and every folder it's in, outermost first, once each.
    fn make(&mut self, folder: &Path, made: &mut HashSet<PathBuf>) {
        if folder.as_os_str().is_empty() || made.contains(&lower(folder)) {
            return;
        }
        if let Some(parent) = folder.parent() {
            self.make(parent, made);
        }
        self.note_top(folder, made);
        made.insert(lower(folder));
        self.folders.push(folder.to_path_buf());
    }

    fn note_top(&mut self, path: &Path, made: &mut HashSet<PathBuf>) {
        if path.components().count() == 1 && made.insert(lower(path)) {
            self.top.push(file_name(path));
        }
    }
}

/// Whether the archive holds nothing but one folder called `name`.
fn holds_only(tree: &Tree, name: &str) -> bool {
    match tree.list(Path::new("")) {
        Some([only]) => only.is_dir() && only.name.to_lowercase() == name.to_lowercase(),
        _ => false,
    }
}

/// The name each chosen item arrives under (numbered if two have the same), by its place in small
/// letters.
fn arrivals(items: &[PathBuf]) -> HashMap<PathBuf, PathBuf> {
    let mut taken = HashSet::new();
    items
        .iter()
        .filter_map(|item| {
            let arrives = free(Path::new(""), &file_name(item), &mut taken)?;
            Some((lower(item), arrives))
        })
        .collect()
}

/// Where the item at `path` arrives: under the outermost chosen folder it's in (or as itself).
fn arrives_at(path: &Path, chosen: &HashMap<PathBuf, PathBuf>) -> Option<PathBuf> {
    let mut at = PathBuf::new();
    let mut parts = path.components();
    while let Some(Component::Normal(part)) = parts.next() {
        at.push(part);
        if let Some(arrives) = chosen.get(&lower(&at)) {
            let rest = parts.as_path();
            return Some(if rest.as_os_str().is_empty() {
                arrives.clone()
            } else {
                arrives.join(rest)
            });
        }
    }
    None
}
