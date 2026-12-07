//! Making an archive (Phase 6 task 2c): what the new file is called and where it goes, and
//! everything that goes into it ([`gather`]), each item with its place inside.
//!
//! Links (junctions, symbolic links) are left out and counted, never followed: what they point to
//! belongs somewhere else, and following them could go round forever. Anything else that can't be
//! read stops it: an archive quietly missing a file could cost someone that file.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Kind;
use crate::entry::{Entry, EntryKind};
use crate::file_ops::names::{self, BadName};
use crate::file_ops::{paths, plan::free_name_among};
use crate::fs::{Fs, FsError};
use crate::measure::Measured;

/// Whether to spend time on making it small.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effort {
    Faster,
    #[default]
    Normal,
    Smallest,
}

impl Kind {
    /// The ending a new archive of this kind gets.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Zip => ".zip",
            Self::SevenZip => ".7z",
            Self::Tar => ".tar",
            Self::TarGz => ".tar.gz",
        }
    }

    /// Whether it can be locked with a password.
    pub fn can_lock(self) -> bool {
        matches!(self, Self::Zip | Self::SevenZip)
    }
}

/// What's wrong with the name typed for a new archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameProblem {
    Bad(BadName),
    Taken,
}

/// The new archive's whole name: `typed` and its ending (not twice, if that was typed too).
pub fn full_name(typed: &str, kind: Kind) -> String {
    let typed = typed.trim();
    let ending = kind.ending();
    let has_it = typed.len() > ending.len()
        && typed.is_char_boundary(typed.len() - ending.len())
        && typed[typed.len() - ending.len()..].eq_ignore_ascii_case(ending);
    if has_it {
        typed.to_owned()
    } else {
        format!("{typed}{ending}")
    }
}

/// What's wrong with calling it `typed`, if anything. `taken`: the names already in its folder, as
/// [`paths::part`] gives them.
pub fn check_name(typed: &str, kind: Kind, taken: &HashSet<OsString>) -> Option<NameProblem> {
    if typed.trim().is_empty() {
        return Some(NameProblem::Bad(BadName::Empty));
    }
    let full = full_name(typed, kind);
    if let Err(bad) = names::check(&full) {
        return Some(NameProblem::Bad(bad));
    }
    taken
        .contains(&paths::part(OsStr::new(&full)))
        .then_some(NameProblem::Taken)
}

/// The name to offer (without its ending): `base`, or "base (2)" and so on if that's taken.
pub fn free_base(base: &str, kind: Kind, taken: &HashSet<OsString>) -> String {
    let ending = kind.ending();
    // Numbered before the whole ending: "a (2).tar.gz", which the usual names would split at ".gz".
    let with_ending = taken.iter().filter_map(|name| {
        let name = name.to_str()?;
        let cut = name.len().checked_sub(ending.len())?;
        let (stem, end) = (name.get(..cut)?, name.get(cut..)?);
        end.eq_ignore_ascii_case(ending).then(|| stem.to_owned())
    });
    free_name_among(with_ending, base, true).unwrap_or_else(|| base.to_owned())
}

/// The items to pack: those inside another one of them are left to it, and none comes twice.
pub fn without_nested(items: &[(PathBuf, Entry)]) -> Vec<(PathBuf, Entry)> {
    let folders: HashSet<Vec<OsString>> = items
        .iter()
        .filter(|(_, entry)| entry.kind == EntryKind::Dir)
        .map(|(path, _)| paths::key(path))
        .collect();
    let mut seen = HashSet::new();
    items
        .iter()
        .filter(|(path, _)| !paths::inside_any(path, &folders) && seen.insert(paths::key(path)))
        .cloned()
        .collect()
}

/// The folder the archive of `items` goes into: the one they're all in; else the folder `shown`, if
/// they're all somewhere in it; else the first one's.
pub fn place_for(items: &[PathBuf], shown: &Path) -> Option<PathBuf> {
    let first = items.first()?.parent()?;
    let together = items
        .iter()
        .all(|item| item.parent().is_some_and(|p| paths::same(p, first)));
    let under = items.iter().all(|item| paths::is_within(item, shown));
    Some(if !together && under { shown } else { first }.to_path_buf())
}

/// What to call the archive of `items` (without its ending): after the only one, or after the folder
/// `into` it goes into. `None` if that has no name of its own (a drive).
pub fn name_after(items: &[(PathBuf, Entry)], into: &Path) -> Option<String> {
    match items {
        [(_, entry)] => {
            let name = entry.name.as_ref();
            let stem = names::stem_len(name, entry.kind != EntryKind::File);
            let stem = name[..stem].trim_end_matches([' ', '.']);
            Some(if stem.is_empty() { name } else { stem }.to_owned())
        }
        _ => Some(into.file_name()?.to_string_lossy().into_owned()),
    }
}

/// One item going into an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    /// The item on the disk.
    pub from: PathBuf,
    /// Its place in the archive, with `/` between folders.
    pub to: String,
    pub is_folder: bool,
    /// A file's size in bytes.
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Everything going into an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// A folder comes before what's in it.
    pub items: Vec<Going>,
    pub total: Measured,
    /// Links left out.
    pub links: usize,
}

/// Why nothing was gathered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ungathered {
    /// It was stopped.
    Stopped,
    /// This item couldn't be read.
    Unreadable(PathBuf, FsError),
    /// This item's name holds something no archive can.
    Unnameable(PathBuf),
}

/// Finds everything in `sources`, folders to the bottom. Two with the same name (from different
/// folders) are both kept: "a (2).txt". `go_on` is asked all along; `false` stops it. Reads the disk.
pub fn gather(
    sources: &[PathBuf],
    fs: &dyn Fs,
    go_on: &dyn Fn() -> bool,
) -> Result<Gathered, Ungathered> {
    let mut all = Gathered::default();
    let mut tops: HashSet<OsString> = HashSet::new();
    for source in sources {
        if !go_on() {
            return Err(Ungathered::Stopped);
        }
        let entry = fs
            .metadata(source)
            .map_err(|e| Ungathered::Unreadable(source.clone(), e))?;
        let name = plain_name(source)?;
        let is_folder = entry.kind != EntryKind::File;
        let name = free_name_among(&tops, &name, is_folder)
            .ok_or_else(|| Ungathered::Unnameable(source.clone()))?;
        tops.insert(OsString::from(&name));
        // Folders still to look in; the last found first, so a folder's items stay together.
        let mut to_read = Vec::new();
        add(&mut all, &mut to_read, source.clone(), name, &entry);
        while let Some((folder, place)) = to_read.pop() {
            if !go_on() {
                return Err(Ungathered::Stopped);
            }
            let mut inside = fs
                .read_dir(&folder)
                .map_err(|e| Ungathered::Unreadable(folder.clone(), e))?;
            inside.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in &inside {
                let path = entry.path_in(&folder);
                let to = format!("{place}/{}", plain_name(&path)?);
                add(&mut all, &mut to_read, path, to, entry);
            }
        }
    }
    Ok(all)
}

fn plain_name(path: &Path) -> Result<String, Ungathered> {
    path.file_name()
        .and_then(OsStr::to_str)
        .map(str::to_owned)
        .ok_or_else(|| Ungathered::Unnameable(path.to_path_buf()))
}

fn add(
    all: &mut Gathered,
    to_read: &mut Vec<(PathBuf, String)>,
    from: PathBuf,
    to: String,
    entry: &Entry,
) {
    let is_folder = match entry.kind {
        EntryKind::Link => {
            all.links += 1;
            return;
        }
        EntryKind::Dir => true,
        EntryKind::File => false,
    };
    if is_folder {
        all.total.folders += 1;
        to_read.push((from.clone(), to.clone()));
    } else {
        all.total.files += 1;
        all.total.bytes = all.total.bytes.saturating_add(entry.size);
    }
    all.items.push(Going {
        from,
        to,
        is_folder,
        size: if is_folder { 0 } else { entry.size },
        modified: entry.modified,
    });
}
