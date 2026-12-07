//! [`Shelf`]: where files taken straight out of an archive are kept (Phase 6 task 2b-2): opened
//! with their program, copied with Ctrl+C or dragged out. They have to be real files for that, for
//! as long as Shile runs.
//!
//! Each run of Shile has a folder of its own in `%APPDATA%\Shile\unpacked`, and in it one numbered
//! folder for each time something was taken out ([`Place`]), filled by a [`super::staging::Staging`].
//! It's cleared when Shile closes. What can't go then (a program still has it open), or was left by
//! a crash, goes the next time Shile starts ([`clear_leftovers`]).
//!
//! What keeps clearing safe, with no list of what was made to go by after a crash:
//! - **A file that was written to stays.** Windows marks every file that's made or written to; Shile
//!   takes that mark off its own once they're unpacked, so one that has it is someone's work (an
//!   edited document, or one saved beside it).
//! - While a numbered folder is still being filled, a marker file beside it says so: nobody was
//!   given anything in it yet, so all of it can go.
//! - Links are never followed, and folders go only once empty.
//! - Another Shile's folder is left alone while it runs: it holds a file open that says so, which
//!   Windows takes away when that Shile ends, however it ends.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use shile_core::FsError;

use super::staging::{remove_read_only, remove_unchanged};
use crate::long_path;

/// `FILE_FLAG_DELETE_ON_CLOSE`: Windows takes the file away once Shile lets go of it.
const DELETE_ON_CLOSE: u32 = 0x0400_0000;
/// `FILE_ATTRIBUTE_REPARSE_POINT`: a link of some kind.
const LINK: u32 = 0x400;

/// The ending of the file that says a run's folder is in use.
const IN_USE: &str = "in-use";
/// The ending of the marker beside a folder still being filled.
const UNFINISHED: &str = "unfinished";

/// This run's folder.
pub struct Shelf {
    root: PathBuf,
    /// Held open as long as the folder is in use.
    in_use: File,
    places: u32,
}

/// A folder to unpack into (not made yet: the staging makes it).
pub struct Place {
    pub folder: PathBuf,
    marker: PathBuf,
}

impl Shelf {
    /// Makes this run's folder in `base`; `unique` tells it from any other.
    pub fn open(base: &Path, unique: u64) -> Result<Self, FsError> {
        std::fs::create_dir_all(base)?;
        let root = base.join(format!("{unique:x}"));
        // Before the folder, so it's never there without it while Shile runs.
        let in_use = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(DELETE_ON_CLOSE)
            .open(beside(&root, IN_USE))?;
        std::fs::create_dir(&root)?;
        Ok(Self {
            root,
            in_use,
            places: 0,
        })
    }

    /// The folder everything on the shelf is in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A new folder to unpack into.
    pub fn place(&mut self) -> Result<Place, FsError> {
        self.places += 1;
        let folder = self.root.join(self.places.to_string());
        let marker = beside(&folder, UNFINISHED);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)?;
        Ok(Place { folder, marker })
    }

    /// Clears the folder: Shile is closing. Every staging in it must have been cleared or settled.
    pub fn close(self) {
        drop(self.in_use);
        clear(&self.root);
    }
}

impl Place {
    /// Everything in it is unpacked and settled: other programs may have it now.
    pub fn finished(self) -> Result<(), FsError> {
        Ok(std::fs::remove_file(self.marker)?)
    }

    /// Nothing came of it (it was stopped, or failed): the marker goes too, unless something is left
    /// for [`Shelf::close`] to clear.
    pub fn abandoned(self) {
        if !self.folder.exists() {
            remove_read_only(&self.marker);
        }
    }
}

/// `path` with another ending added to its name.
fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ending);
    name.into()
}

/// Clears what earlier runs left in `base`.
pub fn clear_leftovers(base: &Path) {
    for (path, meta) in items(base) {
        if meta.is_dir() && !is_link(&meta) {
            match std::fs::remove_file(beside(&path, IN_USE)) {
                Ok(()) => clear(&path),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => clear(&path),
                // Another Shile is using it.
                Err(_) => {}
            }
        }
    }
}

/// Clears one run's folder.
fn clear(root: &Path) {
    for (path, meta) in items(root) {
        if !meta.is_dir() || is_link(&meta) {
            continue;
        }
        let marker = beside(&path, UNFINISHED);
        let unfinished = marker.is_file();
        sweep(&path, unfinished);
        if unfinished && !path.exists() {
            remove_read_only(&marker);
        }
    }
    // Markers of folders that never came to be, or went already.
    for (path, meta) in items(root) {
        let is_marker = path.extension().is_some_and(|e| e == UNFINISHED);
        if meta.is_file() && is_marker && !path.with_extension("").exists() {
            remove_read_only(&path);
        }
    }
    remove_if_empty(root);
}

/// Takes away the files in `folder` that nobody wrote to (`all`: every file), then the folders left
/// empty.
fn sweep(folder: &Path, all: bool) {
    for (path, meta) in items(folder) {
        if is_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            sweep(&path, all);
        } else if all {
            remove_read_only(&path);
        } else {
            remove_unchanged(&path);
        }
    }
    remove_if_empty(folder);
}

fn remove_if_empty(folder: &Path) {
    // Windows refuses for one that isn't empty.
    if let Err(e) = std::fs::remove_dir(long_path::long(folder)) {
        log::info!("a folder of unpacked files stays for now: {e}");
    }
}

/// What's in `folder`, links not followed (nothing, if it can't be read).
fn items(folder: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    std::fs::read_dir(long_path::long(folder))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((folder.join(e.file_name()), e.metadata().ok()?)))
        .collect()
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_attributes() & LINK != 0
}

#[cfg(test)]
mod tests {
    use super::super::staging::Staging;
    use super::*;

    fn fill(place: &Place, settled: bool) -> Staging {
        let mut staging = Staging::make(&place.folder, None).expect("made");
        staging.folder(Path::new("in")).expect("folder");
        for name in ["a.txt", r"in\b.txt"] {
            staging.start(Path::new(name)).expect("started");
            staging.write(b"packed").expect("written");
            staging.finish(None).expect("finished");
        }
        if settled {
            staging.settle(true).expect("settled");
        }
        staging
    }

    /// As a crash would: nothing tidied, but Windows lets go of the file that says it's in use.
    fn crash(shelf: Shelf, stagings: Vec<Staging>) {
        stagings.into_iter().for_each(std::mem::forget);
        drop(shelf);
    }

    fn left(folder: &Path) -> usize {
        items(folder).len()
    }

    #[test]
    fn closing_clears_it_all() {
        let dir = tempfile::tempdir().expect("temp folder");
        let mut shelf = Shelf::open(dir.path(), 7).expect("opened");
        let place = shelf.place().expect("a place");
        let staging = fill(&place, true);
        place.finished().expect("finished");
        // Two that came to nothing.
        shelf.place().expect("a place").abandoned();
        assert_eq!(left(shelf.root()), 1);
        shelf.place().expect("a place");
        drop(staging);
        shelf.close();
        assert_eq!(left(dir.path()), 0);
    }

    #[test]
    fn leftovers_go_but_never_what_someone_wrote() {
        let dir = tempfile::tempdir().expect("temp folder");
        let outside = tempfile::tempdir().expect("temp folder");
        let mut shelf = Shelf::open(dir.path(), 7).expect("opened");
        let given = shelf.place().expect("a place");
        let kept = given.folder.clone();
        let first = fill(&given, true);
        given.finished().expect("finished");
        let half = shelf.place().expect("a place");
        let half_folder = half.folder.clone();
        let second = fill(&half, false);
        let mine = kept.join(r"in\my edit.txt");
        std::fs::write(&mine, "mine").expect("written");
        crash(shelf, vec![first, second]);
        std::fs::write(outside.path().join("x.txt"), "x").expect("written");

        clear_leftovers(dir.path());
        assert_eq!(std::fs::read(&mine).expect("kept"), b"mine");
        assert!(!kept.join("a.txt").exists());
        assert!(!kept.join(r"in\b.txt").exists());
        assert!(!half_folder.exists());
        assert!(outside.path().join("x.txt").exists());

        // Again, once the edit is gone.
        std::fs::remove_file(&mine).expect("removed");
        clear_leftovers(dir.path());
        assert_eq!(left(dir.path()), 0);
    }

    #[test]
    fn links_are_never_followed() {
        let dir = tempfile::tempdir().expect("temp folder");
        let outside = tempfile::tempdir().expect("temp folder");
        let theirs = outside.path().join("theirs.txt");
        std::fs::write(&theirs, "theirs").expect("written");
        super::super::in_place::settle(&theirs, false).expect("as if unpacked");
        let mut shelf = Shelf::open(dir.path(), 7).expect("opened");
        let place = shelf.place().expect("a place");
        let staging = fill(&place, true);
        let link = place.folder.join("link");
        place.finished().expect("finished");
        // A junction needs no special rights.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .expect("run");
        assert!(made.status.success());
        crash(shelf, vec![staging]);
        clear_leftovers(dir.path());
        assert!(theirs.exists());
        std::fs::remove_dir(&link).expect("only the link goes");
    }

    #[test]
    fn a_running_shiles_files_are_left_alone() {
        let dir = tempfile::tempdir().expect("temp folder");
        let mut shelf = Shelf::open(dir.path(), 7).expect("opened");
        let place = shelf.place().expect("a place");
        let staging = fill(&place, true);
        let file = place.folder.join("a.txt");
        place.finished().expect("finished");
        clear_leftovers(dir.path());
        assert!(file.exists());
        assert!(staging.is_untouched());
        drop(staging);
        shelf.close();
        assert_eq!(left(dir.path()), 0);
    }
}
