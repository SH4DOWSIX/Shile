//! Archives (zip, 7z, tar) opened like folders (Phase 6 task 2a; owner's pick Z1). A place inside
//! one is an ordinary location that goes on past the archive's name ([`shile_core::archive`]).
//!
//! - [`browse`]: [`BrowseFs`], the file system folder views list through. It reads archives itself
//!   and hands everything else to Windows.
//! - [`extract`]: unpacking (task 2b), on a helper thread, into a temporary folder.
//! - [`compress`]: making an archive (task 2c), in a temporary folder too.
//! - [`take_out`]: the same for opening, copying or dragging single items, into Shile's own folder.
//! - [`look`]: what previews show of an archive and of the files in it (task 2d).
//! - [`password`]: the passwords typed for locked archives, kept only while Shile runs.
//! - Here: what the window may ask without touching the disk. Is this folder an archive, or in one
//!   ([`inside`])? Is this item packed in one ([`is_packed`])? What does it hold ([`facts`])?
//!
//! Whether "old.zip" is an archive or a real folder with that name is only known once it's been
//! looked at. Until then it counts as an archive, so nothing is offered that couldn't be done there.

mod browse;
pub mod compress;
pub mod extract;
pub mod look;
pub mod password;
pub mod take_out;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use shile_core::archive::{self, Inside, Kind};
use shile_core::{Entry, Location};

pub use browse::{BrowseFs, facts, version};

/// Real folders found to be named like archives.
static REAL_FOLDERS: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

/// Notes that `path` is a real folder, if it's named like an archive.
pub fn note_real_folder(path: &Path) {
    let named_so = path.file_name().and_then(|n| n.to_str()).and_then(Kind::of);
    if named_so.is_some() {
        REAL_FOLDERS
            .lock()
            .get_or_insert_default()
            .insert(key(path));
    }
}

/// Forgets that `path` was a real folder: there's a file there now, or nothing.
fn forget_real_folder(path: &Path) {
    if let Some(known) = REAL_FOLDERS.lock().as_mut() {
        known.remove(&key(path));
    }
}

/// The folders `path` is in, and itself, that were found to be real folders named like archives.
fn noted_along(path: &Path) -> Vec<PathBuf> {
    match REAL_FOLDERS.lock().as_ref() {
        Some(known) if !known.is_empty() => path
            .ancestors()
            .filter(|part| known.contains(&key(part)))
            .map(Path::to_path_buf)
            .collect(),
        _ => Vec::new(),
    }
}

/// Notes what a listing of the real folder `dir` shows: a file where a folder named like an archive
/// was before is an archive.
fn note_listed(dir: &Path, entries: &[Entry]) {
    let mut known = REAL_FOLDERS.lock();
    let Some(known) = known.as_mut().filter(|known| !known.is_empty()) else {
        return;
    };
    for entry in entries {
        if !entry.opens_as_folder() && Kind::of(&entry.name).is_some() {
            known.remove(&key(&entry.path_in(dir)));
        }
    }
}

fn key(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}

/// Where `path` enters an archive, if it does (its own top included).
pub fn split(path: &Path) -> Option<Inside> {
    archive::split(path, &|part| {
        REAL_FOLDERS
            .lock()
            .as_ref()
            .is_some_and(|known| known.contains(&key(part)))
    })
}

/// Whether the folder `path` is an archive or a place inside one.
pub fn inside(path: &Path) -> bool {
    split(path).is_some()
}

/// Whether the item at `path` is packed in an archive (an archive itself is an ordinary file).
pub fn is_packed(path: &Path) -> bool {
    split(path).is_some_and(|at| !at.inner.as_os_str().is_empty())
}

/// Whether the file at `path` is an archive Shile opens itself (not one packed in another).
pub fn is_archive(path: &Path) -> bool {
    split(path).is_some_and(|at| at.inner.as_os_str().is_empty())
}

/// The real folder to show in the sidebar's tree for `location`: itself, or the one the archive
/// is in.
pub fn outside(location: &Location) -> Location {
    let mut at = location.clone();
    while inside(&at.path()) {
        match at.parent() {
            Some(parent) => at = parent,
            None => break,
        }
    }
    at
}

/// The place the file at `path` opens as, when it's an archive Shile opens itself (not one packed
/// in another).
pub fn opens_at(path: &Path) -> Option<Location> {
    if !is_archive(path) {
        return None;
    }
    Location::parse_with(path.to_str()?, None, &|_| None).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_inside_archives_are_told_from_folders() {
        let at = |text: &str| Location::parse_with(text, None, &|_| None).expect("a place");
        assert!(inside(Path::new(r"C:\mod-test\a.zip")));
        assert!(inside(Path::new(r"C:\mod-test\a.zip\x")));
        assert!(!inside(Path::new(r"C:\mod-test\x")));
        assert!(is_packed(Path::new(r"C:\mod-test\a.zip\x")));
        assert!(!is_packed(Path::new(r"C:\mod-test\a.zip")));
        assert_eq!(outside(&at(r"C:\mod-test\a.zip\x")), at(r"C:\mod-test"));
        assert_eq!(outside(&at(r"C:\mod-test\x")), at(r"C:\mod-test\x"));
        assert_eq!(
            opens_at(Path::new(r"C:\mod-test\a.zip")),
            Some(at(r"C:\mod-test\a.zip"))
        );
        assert_eq!(opens_at(Path::new(r"C:\mod-test\a.zip\b.zip")), None);
        assert_eq!(opens_at(Path::new(r"C:\mod-test\a.txt")), None);
        note_real_folder(Path::new(r"C:\mod-test\Real.zip"));
        assert!(!inside(Path::new(r"C:\mod-test\real.zip\x")));
    }
}
