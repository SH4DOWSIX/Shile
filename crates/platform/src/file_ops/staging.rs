//! [`Staging`]: the temporary folder an archive is unpacked into (Phase 6 task 2b), or made in (2c),
//! inside the folder the items go into, so its items can then be moved to their real names at once. Nothing
//! half-written is ever under a real name (rule S4).
//!
//! What keeps it safe:
//! - Its folder and everything in it is made new; nothing that's there is ever opened to write.
//! - Only plain names inside it are taken (no `..`, no drive, no stream), whatever the archive says.
//! - Files get the archive's "downloaded from the internet" note, where the drive can hold one.
//! - Clearing it ([`Staging`] dropped, or [`clear_all`] when Shile quits) takes away **only what it
//!   made itself and is still there**, item by item: something another program put in it stays,
//!   and with it the folder.
//! - Items handed to other programs from here ([`super::shelf`]) are settled first
//!   ([`Staging::settle`]): from then on, a file something wrote to is never taken away.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::SystemTime;

use parking_lot::Mutex;
use shile_core::FsError;

use super::in_place;
use crate::long_path;

/// The staging folders not cleared yet.
static LIVE: Mutex<Vec<Weak<Mutex<Made>>>> = Mutex::new(Vec::new());

/// A temporary folder to unpack into. Cleared when dropped, which can take a while: drop it on a
/// helper thread.
pub struct Staging {
    root: PathBuf,
    made: Arc<Mutex<Made>>,
    /// The note each file gets.
    note: Option<Vec<u8>>,
    open: Option<(PathBuf, File)>,
}

/// What a staging folder made, to take away again.
struct Made {
    root: PathBuf,
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    known: HashSet<PathBuf>,
    cleared: bool,
    /// Other programs may have the files: only those still as they were made are taken away.
    settled: bool,
}

impl Staging {
    /// Makes the folder `root`, which mustn't be there yet. Its files will get `note`, if the drive
    /// can hold such notes (a USB stick usually can't).
    pub fn make(root: &Path, note: Option<Vec<u8>>) -> Result<Self, FsError> {
        std::fs::create_dir(long_path::long(root))?;
        let made = Arc::new(Mutex::new(Made {
            root: root.to_path_buf(),
            files: Vec::new(),
            folders: Vec::new(),
            known: HashSet::new(),
            cleared: false,
            settled: false,
        }));
        let mut live = LIVE.lock();
        live.retain(|other| other.strong_count() > 0);
        live.push(Arc::downgrade(&made));
        drop(live);
        // Tried on the folder itself first: if it can't be written there, it's the drive.
        let note = note.filter(|note| {
            in_place::write_note(root, note)
                .inspect_err(|e| log::info!("this drive can't hold download notes: {e}"))
                .is_ok()
        });
        Ok(Self {
            root: root.to_path_buf(),
            made,
            note,
            open: None,
        })
    }

    /// Makes the folder `inside` (in one made before it).
    pub fn folder(&mut self, inside: &Path) -> Result<(), FsError> {
        let path = self.place(inside)?;
        let mut made = self.made.lock();
        made.check()?;
        std::fs::create_dir(long_path::long(&path))?;
        made.folders.push(path.clone());
        made.known.insert(path);
        Ok(())
    }

    /// Starts the new file `inside`, in a folder made before.
    pub fn start(&mut self, inside: &Path) -> Result<(), FsError> {
        let path = self.place(inside)?;
        let mut made = self.made.lock();
        made.check()?;
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(long_path::long(&path))?;
        made.files.push(path.clone());
        self.open = Some((path, file));
        Ok(())
    }

    /// Adds to the file started last.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), FsError> {
        match &mut self.open {
            Some((_, file)) => Ok(file.write_all(bytes)?),
            None => Err(FsError::NotFound),
        }
    }

    /// The file started last, for a writer that goes back and forth in it (making an archive).
    pub fn file(&mut self) -> Result<&mut File, FsError> {
        match &mut self.open {
            Some((_, file)) => Ok(file),
            None => Err(FsError::NotFound),
        }
    }

    /// The file started last is complete: gives it its note and its date.
    pub fn finish(&mut self, modified: Option<SystemTime>) -> Result<(), FsError> {
        let Some((path, file)) = self.open.take() else {
            return Err(FsError::NotFound);
        };
        if let Some(note) = &self.note {
            in_place::write_note(&path, note)?;
        }
        // Last, since writing changes it. A date the drive can't hold isn't worth failing for.
        if let Some(modified) = modified
            && let Err(e) = file.set_modified(modified)
        {
            log::debug!("an extracted file keeps today's date: {e}");
        }
        Ok(())
    }

    /// Everything is unpacked, and other programs may get it now: from here on a file that's
    /// written to counts as someone's work and stays when the rest goes. `read_only`: programs
    /// are to leave the files as they are.
    pub fn settle(&mut self, read_only: bool) -> Result<(), FsError> {
        let mut made = self.made.lock();
        made.check()?;
        for file in &made.files {
            in_place::settle(file, read_only)?;
        }
        // Not before: if it fails part-way nobody gets any of it, and all of it goes.
        made.settled = true;
        Ok(())
    }

    /// Whether everything settled here is still there, as it was. Reads the disk.
    pub fn is_untouched(&self) -> bool {
        let made = self.made.lock();
        !made.cleared
            && made.settled
            && made
                .files
                .iter()
                .all(|file| in_place::changed_since(file) == Ok(false))
            && made
                .folders
                .iter()
                .all(|folder| long_path::long(folder).is_dir())
    }

    /// Where `inside` is, if it's made of plain names only and in a folder made here.
    fn place(&self, inside: &Path) -> Result<PathBuf, FsError> {
        let plain = inside.components().all(|part| match part {
            Component::Normal(name) => !name.to_string_lossy().contains(':'),
            _ => false,
        });
        let path = self.root.join(inside);
        let in_folder = path
            .parent()
            .is_some_and(|p| p == self.root || self.made.lock().known.contains(p));
        if plain && in_folder {
            Ok(path)
        } else {
            Err(FsError::Other("it has no safe place".to_owned()))
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // Windows won't take away a file that's still open.
        self.open = None;
        self.made.lock().clear();
    }
}

impl Made {
    /// Nothing more is made once it's been cleared (Shile is quitting).
    fn check(&self) -> Result<(), FsError> {
        if self.cleared {
            Err(FsError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Takes away what's still here of what was made.
    fn clear(&mut self) {
        if std::mem::replace(&mut self.cleared, true) {
            return;
        }
        // Everything was moved out: only the folder itself is left.
        if std::fs::remove_dir(long_path::long(&self.root)).is_ok() {
            return;
        }
        for file in &self.files {
            if self.settled {
                remove_unchanged(file);
            } else {
                remove(file, |path| std::fs::remove_file(path));
            }
        }
        for folder in self.folders.iter().rev().chain([&self.root]) {
            remove(folder, |path| std::fs::remove_dir(path));
        }
    }
}

/// Takes away a settled file, unless something wrote to it since (or that can't be told).
pub(super) fn remove_unchanged(file: &Path) {
    if in_place::changed_since(file) == Ok(false) {
        remove_read_only(file);
    }
}

/// Takes a file of Shile's own away, read-only or not.
pub(super) fn remove_read_only(file: &Path) {
    let long = long_path::long(file);
    if !in_place::writable_for(file, || std::fs::remove_file(&long)) {
        log::info!("an unpacked file is still in use: it goes the next time Shile starts");
    }
}

/// Takes one item away, trying again for a moment if a virus scanner still has it open.
fn remove(path: &Path, how: impl Fn(&Path) -> std::io::Result<()>) {
    let long = long_path::long(path);
    for wait in [0, 50, 250] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match how(&long) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => break,
            Err(_) => {}
        }
    }
    log::warn!("part of a temporary folder couldn't be taken away");
}

/// Clears every staging folder still there (Shile is quitting).
pub fn clear_all() {
    let live = std::mem::take(&mut *LIVE.lock());
    for made in live.iter().filter_map(Weak::upgrade) {
        made.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const NOTE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

    fn staged(note: Option<Vec<u8>>) -> (tempfile::TempDir, PathBuf, Staging) {
        let dir = tempfile::tempdir().expect("temp folder");
        let root = dir.path().join("staged");
        let staging = Staging::make(&root, note).expect("made");
        (dir, root, staging)
    }

    fn file(staging: &mut Staging, inside: &str, bytes: &[u8]) {
        staging.start(Path::new(inside)).expect("started");
        staging.write(bytes).expect("written");
        staging.finish(None).expect("finished");
    }

    #[test]
    fn files_keep_their_date_and_get_the_note() {
        let (_dir, root, mut staging) = staged(Some(NOTE.to_vec()));
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        staging.start(Path::new("a.exe")).expect("started");
        staging.write(b"con").expect("written");
        staging.write(b"tents").expect("written");
        staging.finish(Some(old)).expect("finished");
        let path = root.join("a.exe");
        assert_eq!(std::fs::read(&path).expect("read"), b"contents");
        assert_eq!(in_place::read_note(&path), Ok(Some(NOTE.to_vec())));
        let modified = std::fs::metadata(&path).and_then(|m| m.modified());
        assert_eq!(modified.expect("a date"), old);
    }

    #[test]
    fn only_plain_places_inside_it_are_taken() {
        let (dir, _root, mut staging) = staged(None);
        for bad in [
            r"..\up.txt",
            "..",
            "",
            r"C:\x.txt",
            r"\x.txt",
            r"\\server\share\x.txt",
            "a.txt:stream",
            r"not made\x.txt",
        ] {
            assert!(staging.start(Path::new(bad)).is_err(), "{bad}");
            assert!(staging.folder(Path::new(bad)).is_err(), "{bad}");
        }
        let around = std::fs::read_dir(dir.path()).expect("listed").count();
        assert_eq!(around, 1, "only the staging folder");
    }

    #[test]
    fn nothing_there_is_ever_written_over() {
        let (_dir, root, mut staging) = staged(None);
        assert!(Staging::make(&root, None).is_err());
        std::fs::write(root.join("theirs.txt"), "theirs").expect("written");
        assert_eq!(
            staging.start(Path::new("theirs.txt")),
            Err(FsError::AlreadyExists)
        );
        // And what Shile didn't make stays when it clears up.
        staging.folder(Path::new("in")).expect("made");
        file(&mut staging, r"in\mine.txt", b"mine");
        drop(staging);
        assert!(!root.join("in").exists());
        assert_eq!(
            std::fs::read(root.join("theirs.txt")).expect("still there"),
            b"theirs"
        );
    }

    #[test]
    fn a_settled_file_someone_wrote_to_is_never_taken_away() {
        for read_only in [false, true] {
            let (_dir, root, mut staging) = staged(Some(NOTE.to_vec()));
            staging.folder(Path::new("in")).expect("made");
            for name in [
                "same.txt",
                r"in\edited.txt",
                r"in\saved over.txt",
                "gone.txt",
            ] {
                file(&mut staging, name, b"packed");
            }
            staging.settle(read_only).expect("settled");
            assert!(staging.is_untouched());
            let same = std::fs::metadata(root.join("same.txt")).expect("there");
            assert_eq!(same.permissions().readonly(), read_only);
            // A program that insists, one that writes a new file in its place, and one that adds
            // its own beside them.
            let edited = root.join(r"in\edited.txt");
            in_place::settle(&edited, false).expect("writable");
            let mut open = OpenOptions::new()
                .append(true)
                .open(&edited)
                .expect("opened");
            open.write_all(b"!").expect("written");
            drop(open);
            let over = root.join(r"in\saved over.txt");
            std::fs::write(root.join("new.tmp"), "theirs").expect("written");
            in_place::settle(&over, false).expect("writable");
            std::fs::rename(root.join("new.tmp"), &over).expect("saved over");
            std::fs::write(root.join("added.txt"), "added").expect("written");
            in_place::settle(&root.join("gone.txt"), false).expect("writable");
            std::fs::remove_file(root.join("gone.txt")).expect("removed");
            assert!(!staging.is_untouched());
            drop(staging);
            assert!(!root.join("same.txt").exists());
            assert_eq!(std::fs::read(&edited).expect("kept"), b"packed!");
            assert_eq!(std::fs::read(&over).expect("kept"), b"theirs");
            assert!(root.join("added.txt").exists());
        }
    }

    #[test]
    fn it_goes_when_dropped_even_part_way_and_moved_items_stay() {
        let (dir, root, mut staging) = staged(Some(NOTE.to_vec()));
        staging.folder(Path::new("photos")).expect("made");
        file(&mut staging, r"photos\a.jpg", b"a");
        file(&mut staging, "b.jpg", b"b");
        staging.start(Path::new("half.bin")).expect("started");
        staging.write(b"ha").expect("written");
        let moved = dir.path().join("photos");
        std::fs::rename(root.join("photos"), &moved).expect("moved");
        drop(staging);
        assert!(!root.exists());
        assert!(moved.join("a.jpg").exists());
    }
}
