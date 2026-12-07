//! Adding up what's inside folders: how many files and folders, and how many bytes (first used by
//! the "delete for good?" question, Phase 3 task 5; folder sizes in the list come in Phase 4).
//!
//! Reads the disk, so it runs on a helper thread, never the UI thread. Links (junctions, symbolic
//! links) are counted as one item (a folder or a file, as the link says) and never followed:
//! deleting one removes the link, not what it points to, and following them could count things
//! twice or loop forever. Folders that can't be
//! read are counted, so the total can say it's "at least" that much; so are cloud folders whose list
//! isn't on this PC yet, which aren't read either (that would ask the cloud for it). A stop flag ends it early
//! (the question was answered before measuring finished).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::entry::{Entry, EntryKind};
use crate::fs::Fs;

/// What a group of items holds, everything inside folders included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    /// Files (and links to files), at any depth.
    pub files: u64,
    /// Folders (and links to folders, never read inside), at any depth, the items included.
    pub folders: u64,
    /// The files' sizes added together.
    pub bytes: u64,
    /// Folders that couldn't be read: the numbers leave out whatever they hold.
    pub unreadable: u64,
    /// Files and folders whose contents aren't on this PC (counted above too).
    pub online: u64,
}

impl Measured {
    /// Adds `other`'s numbers to these.
    pub fn add(&mut self, other: Self) {
        self.files += other.files;
        self.folders += other.folders;
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.unreadable += other.unreadable;
        self.online += other.online;
    }
}

/// Measures one item, `entry` listed in `dir`: a file is its own size; a folder is everything
/// inside it. `None` if `stop` was set before it finished.
pub fn item(dir: &Path, entry: &Entry, fs: &dyn Fs, stop: &AtomicBool) -> Option<Measured> {
    if entry.kind != EntryKind::Dir {
        return Some(one(entry));
    }
    let mut measured = Measured {
        folders: 1,
        ..Measured::default()
    };
    if entry.attributes.online_only {
        measured.unreadable = 1;
        measured.online = 1;
        return Some(measured);
    }
    let mut to_read: Vec<PathBuf> = vec![entry.path_in(dir)];
    while let Some(folder) = to_read.pop() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(children) = fs.read_dir(&folder) else {
            measured.unreadable += 1;
            continue;
        };
        for child in children {
            if child.kind == EntryKind::Dir {
                measured.folders += 1;
                if child.attributes.online_only {
                    measured.unreadable += 1;
                    measured.online += 1;
                } else {
                    to_read.push(child.path_in(&folder));
                }
            } else {
                measured.add(one(&child));
            }
        }
    }
    Some(measured)
}

/// An item that isn't read inside: a file, or a link (to a folder or a file, never followed).
fn one(entry: &Entry) -> Measured {
    if entry.opens_as_folder() {
        Measured {
            folders: 1,
            ..Measured::default()
        }
    } else {
        Measured {
            files: 1,
            bytes: entry.size,
            online: u64::from(entry.attributes.online_only),
            ..Measured::default()
        }
    }
}

/// Measures every item of `entries` (listed in `dir`): each one's own numbers, in order, and
/// all of them together. `None` if `stop` was set before it finished.
pub fn items(
    dir: &Path,
    entries: &[Entry],
    fs: &dyn Fs,
    stop: &AtomicBool,
) -> Option<(Vec<Measured>, Measured)> {
    let mut each = Vec::with_capacity(entries.len());
    let mut total = Measured::default();
    for entry in entries {
        let measured = item(dir, entry, fs, stop)?;
        total.add(measured);
        each.push(measured);
    }
    Some((each, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;
    use crate::fs::FsError;

    fn entry(fs: &FakeFs, dir: &str, name: &str) -> Entry {
        fs.read_dir(Path::new(dir))
            .unwrap()
            .into_iter()
            .find(|e| e.real_name() == std::ffi::OsStr::new(name))
            .unwrap()
    }

    #[test]
    fn folders_count_everything_inside_them() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\photos\one.jpg", 100)
            .add_file(r"C:\a\photos\trip\two.jpg", 250)
            .add_dir(r"C:\a\photos\empty")
            .add_file(r"C:\a\notes.txt", 7);
        let stop = AtomicBool::new(false);
        let photos = entry(&fs, r"C:\a", "photos");
        let notes = entry(&fs, r"C:\a", "notes.txt");
        let (each, total) = items(Path::new(r"C:\a"), &[photos, notes], &fs, &stop).unwrap();
        assert_eq!(
            each[0],
            Measured {
                files: 2,
                folders: 3,
                bytes: 350,
                ..Measured::default()
            }
        );
        assert_eq!(each[1].bytes, 7);
        assert_eq!(total.files, 3);
        assert_eq!(total.folders, 3);
        assert_eq!(total.bytes, 357);
    }

    #[test]
    fn links_are_one_item_and_never_followed() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\big\huge.bin", 1_000_000);
        let mut link = Entry::dir("shortcut");
        link.kind = EntryKind::Link;
        link.attributes.directory = true;
        fs.add_entry(r"C:\a", link.clone());
        let stop = AtomicBool::new(false);
        // A link to a folder: one folder, nothing behind it counted.
        let measured = item(Path::new(r"C:\a"), &link, &fs, &stop).unwrap();
        assert_eq!(measured.folders, 1);
        assert_eq!(measured.files, 0);
        assert_eq!(measured.bytes, 0);
        // The same inside a folder being measured.
        fs.add_entry(r"C:\b", link);
        fs.add_file(r"C:\b\x.txt", 3);
        let b = entry(&fs, r"C:\", "b");
        let measured = item(Path::new(r"C:\"), &b, &fs, &stop).unwrap();
        assert_eq!(
            (measured.folders, measured.files, measured.bytes),
            (2, 1, 3)
        );
    }

    #[test]
    fn unreadable_folders_are_counted_not_fatal() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\f\ok.txt", 5)
            .add_file(r"C:\a\f\locked\secret.txt", 9);
        fs.fail(r"C:\a\f\locked", FsError::AccessDenied);
        let stop = AtomicBool::new(false);
        let f = entry(&fs, r"C:\a", "f");
        let measured = item(Path::new(r"C:\a"), &f, &fs, &stop).unwrap();
        assert_eq!(measured.bytes, 5);
        assert_eq!(measured.folders, 2);
        assert_eq!(measured.unreadable, 1);
    }

    #[test]
    fn cloud_items_not_on_this_pc_are_counted_and_never_asked_for() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\f\here.txt", 5);
        let mut online = Entry::file("online.mp4", 900);
        online.attributes.online_only = true;
        fs.add_entry(r"C:\a\f", online);
        // Reading this one would count what's in it.
        fs.add_file(r"C:\a\unlisted\x.txt", 7);
        let mut unlisted = Entry::dir("unlisted");
        unlisted.attributes.online_only = true;
        let stop = AtomicBool::new(false);
        let dir = Path::new(r"C:\a");
        let f = entry(&fs, r"C:\a", "f");
        let measured = item(dir, &f, &fs, &stop).unwrap();
        assert_eq!((measured.bytes, measured.files), (905, 2));
        assert_eq!((measured.online, measured.unreadable), (1, 0));
        let measured = item(dir, &unlisted, &fs, &stop).unwrap();
        assert_eq!((measured.files, measured.folders), (0, 1));
        assert_eq!((measured.online, measured.unreadable), (1, 1));
    }

    #[test]
    fn stopping_gives_nothing() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\a\f\x.txt", 5);
        let stop = AtomicBool::new(true);
        let f = entry(&fs, r"C:\a", "f");
        assert_eq!(item(Path::new(r"C:\a"), &f, &fs, &stop), None);
        // A file needs no reading, so it's measured even then.
        let x = entry(&fs, r"C:\a\f", "x.txt");
        assert!(item(Path::new(r"C:\a\f"), &x, &fs, &stop).is_some());
    }
}
