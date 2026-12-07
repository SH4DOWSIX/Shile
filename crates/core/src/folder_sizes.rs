//! Folder sizes in the list's Size column (Phase 4 task 7): the memory of folders measured, so a
//! folder opened again shows its sizes at once, and which folders still need measuring.
//!
//! Measuring itself is [`crate::measure::item`]: it reads folder listings only, never opening a
//! file (no antivirus scans, no online-only files downloaded). This module is pure bookkeeping: a
//! [`SizeCache`] of measured folders, grouped by the folder they're in, each with when it was
//! measured, so one measured long ago (or marked as changed since) is measured again; its old
//! size still shows meanwhile. The app shares one between the window
//! and its helper threads as [`SharedSizes`]. Names and folders compare without case, as Windows
//! does.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::entry::{Entry, EntryKind};
use crate::measure::Measured;
use crate::sort::FolderBytes;

/// How long a measured size is trusted before the folder is measured again when shown.
pub const FRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// How many folders' worth of sizes are kept (the least recently shown are forgotten first).
pub const KEEP_FOLDERS: usize = 200;

/// A folder's size, as measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderSize {
    /// Its files' sizes added together, at any depth.
    pub bytes: u64,
    /// Some folder inside couldn't be read: it holds at least this much.
    pub partial: bool,
    /// Something inside isn't on this PC (a cloud service's online-only files).
    pub some_online: bool,
}

impl From<Measured> for FolderSize {
    fn from(measured: Measured) -> Self {
        Self {
            bytes: measured.bytes,
            partial: measured.unreadable > 0,
            some_online: measured.online > 0,
        }
    }
}

/// A size and when it was measured.
#[derive(Clone, Copy, Debug)]
struct Kept {
    size: FolderSize,
    at: Instant,
    /// Something inside changed since: measure it again.
    changed: bool,
}

/// The sizes measured in one folder, by lowercase name.
#[derive(Debug, Default)]
struct InFolder {
    names: HashMap<String, Kept>,
    /// When it was last used (for forgetting the least recently used).
    used: u64,
}

/// Every folder size measured, grouped by the folder they're in.
#[derive(Debug, Default)]
pub struct SizeCache {
    folders: HashMap<String, InFolder>,
    /// Counts uses, to tell which folder was used least recently.
    clock: u64,
}

/// The one cache, shared by the window and the helper threads measuring.
pub type SharedSizes = Arc<Mutex<SizeCache>>;

/// How a folder (or a name in one) is looked up: lowercase, without a trailing backslash.
fn key(text: &str) -> String {
    text.trim_end_matches(['\\', '/']).to_lowercase()
}

fn folder_key(dir: &Path) -> String {
    key(&dir.to_string_lossy())
}

impl SizeCache {
    /// Remembers `name` in `dir` holding `size`, measured at `at`.
    pub fn put(&mut self, dir: &Path, name: &str, size: FolderSize, at: Instant) {
        self.clock += 1;
        let used = self.clock;
        let folder = self.folders.entry(folder_key(dir)).or_default();
        folder.used = used;
        folder.names.insert(
            key(name),
            Kept {
                size,
                at,
                changed: false,
            },
        );
        self.forget_least_used();
    }

    /// The size remembered for `name` in `dir`, however old.
    pub fn get(&self, dir: &Path, name: &str) -> Option<FolderSize> {
        self.folders
            .get(&folder_key(dir))?
            .names
            .get(&key(name))
            .map(|kept| kept.size)
    }

    /// Every size remembered in `dir`, however old, by lowercase name (to sort by). Counts as a
    /// use of the folder.
    pub fn in_folder(&mut self, dir: &Path) -> FolderBytes {
        self.clock += 1;
        let used = self.clock;
        self.folders
            .get_mut(&folder_key(dir))
            .map(|folder| {
                folder.used = used;
                folder
                    .names
                    .iter()
                    .map(|(name, kept)| (name.clone(), kept.size.bytes))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every size remembered in `dir`, however old, by lowercase name, with whether it's partial.
    pub fn sizes_in(&self, dir: &Path) -> HashMap<String, FolderSize> {
        self.folders
            .get(&folder_key(dir))
            .map(|folder| {
                folder
                    .names
                    .iter()
                    .map(|(name, kept)| (name.clone(), kept.size))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether `name` in `dir` needs measuring at `now`: never measured, changed since, or
    /// measured more than [`FRESH_FOR`] ago.
    pub fn needs_measuring(&self, dir: &Path, name: &str, now: Instant) -> bool {
        self.folders
            .get(&folder_key(dir))
            .and_then(|folder| folder.names.get(&key(name)))
            .is_none_or(|kept| kept.changed || now.saturating_duration_since(kept.at) >= FRESH_FOR)
    }

    /// Marks `name` in `dir` as changed: something inside it changed, so it's measured again.
    pub fn mark_changed(&mut self, dir: &Path, name: &str) {
        if let Some(kept) = self
            .folders
            .get_mut(&folder_key(dir))
            .and_then(|folder| folder.names.get_mut(&key(name)))
        {
            kept.changed = true;
        }
    }

    /// Marks every size in `dir` as changed (F5).
    pub fn mark_folder_changed(&mut self, dir: &Path) {
        if let Some(folder) = self.folders.get_mut(&folder_key(dir)) {
            for kept in folder.names.values_mut() {
                kept.changed = true;
            }
        }
    }

    /// Marks every folder `path` lies in as changed (at any depth: a change deep inside a folder
    /// changes its size and the size of every folder holding it).
    pub fn mark_changed_around(&mut self, path: &Path) {
        let mut child = path;
        while let Some(parent) = child.parent() {
            if let Some(name) = child.file_name() {
                self.mark_changed(parent, &name.to_string_lossy());
            }
            child = parent;
        }
    }

    fn forget_least_used(&mut self) {
        while self.folders.len() > KEEP_FOLDERS {
            let Some(oldest) = self
                .folders
                .iter()
                .min_by_key(|(_, folder)| folder.used)
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            self.folders.remove(&oldest);
        }
    }
}

/// Whether the size of `entry` is measured: real folders only. Links (junctions, symbolic links)
/// aren't followed, so they get no size, as in Explorer's Properties.
pub fn is_measured(entry: &Entry) -> bool {
    entry.kind == EntryKind::Dir
}

/// The folders of `entries` (listed in `dir`) that need measuring at `now`, in the listing's order.
pub fn to_measure(dir: &Path, entries: &[Entry], cache: &SizeCache, now: Instant) -> Vec<Entry> {
    entries
        .iter()
        .filter(|e| is_measured(e) && cache.needs_measuring(dir, &e.name, now))
        .cloned()
        .collect()
}

/// The lookup key of a name, as [`SizeCache::sizes_in`] and [`SizeCache::in_folder`] give them.
pub fn name_key(name: &str) -> String {
    key(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: FolderSize = FolderSize {
        bytes: 900,
        partial: false,
        some_online: false,
    };

    #[test]
    fn sizes_are_remembered_without_case() {
        let mut cache = SizeCache::default();
        let now = Instant::now();
        cache.put(Path::new(r"C:\Users\Me"), "Photos", BIG, now);
        assert_eq!(cache.get(Path::new(r"c:\users\me\"), "PHOTOS"), Some(BIG));
        assert_eq!(cache.get(Path::new(r"C:\Users\Me"), "Music"), None);
        let bytes = cache.in_folder(Path::new(r"C:\USERS\ME"));
        assert_eq!(bytes.get("photos"), Some(&900));
        assert_eq!(cache.sizes_in(Path::new(r"C:\Users\Me")).len(), 1);
    }

    #[test]
    fn old_sizes_are_measured_again() {
        let mut cache = SizeCache::default();
        let then = Instant::now();
        let dir = Path::new(r"D:\Work");
        assert!(cache.needs_measuring(dir, "a", then));
        cache.put(dir, "a", BIG, then);
        assert!(!cache.needs_measuring(dir, "a", then + Duration::from_secs(60)));
        assert!(cache.needs_measuring(dir, "a", then + FRESH_FOR));
        // An old size still shows until the new one arrives.
        assert_eq!(cache.get(dir, "a"), Some(BIG));
    }

    #[test]
    fn only_real_folders_needing_it_are_measured() {
        let mut cache = SizeCache::default();
        let now = Instant::now();
        let dir = Path::new(r"D:\Work");
        cache.put(dir, "done", BIG, now);
        let mut link = Entry::dir("link");
        link.kind = EntryKind::Link;
        let entries = vec![
            Entry::dir("new"),
            Entry::dir("Done"),
            Entry::file("a.txt", 3),
            link,
        ];
        let names: Vec<String> = to_measure(dir, &entries, &cache, now)
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["new"]);
    }

    #[test]
    fn a_change_deep_inside_marks_every_folder_around_it() {
        let mut cache = SizeCache::default();
        let now = Instant::now();
        cache.put(Path::new(r"C:\"), "Data", BIG, now);
        cache.put(Path::new(r"C:\Data"), "Photos", BIG, now);
        cache.put(Path::new(r"C:\Data"), "Music", BIG, now);
        cache.mark_changed_around(Path::new(r"C:\Data\Photos\2026\beach.jpg"));
        let changed = |dir: &str, name: &str| cache.needs_measuring(Path::new(dir), name, now);
        assert!(changed(r"C:\", "Data"));
        assert!(changed(r"C:\Data", "Photos"));
        assert!(!changed(r"C:\Data", "Music"));
        // The old size shows until the new one arrives.
        assert_eq!(cache.get(Path::new(r"C:\Data"), "Photos"), Some(BIG));
        cache.put(Path::new(r"C:\Data"), "Photos", BIG, now);
        assert!(!cache.needs_measuring(Path::new(r"C:\Data"), "Photos", now));
    }

    #[test]
    fn a_whole_folder_changed_and_the_least_used_forgotten() {
        let mut cache = SizeCache::default();
        let now = Instant::now();
        cache.put(Path::new(r"C:\a"), "x", BIG, now);
        cache.mark_folder_changed(Path::new(r"c:\A\"));
        assert!(cache.needs_measuring(Path::new(r"C:\a"), "x", now));
        for n in 0..=KEEP_FOLDERS {
            cache.put(&Path::new(r"C:\many").join(n.to_string()), "x", BIG, now);
        }
        // The first folder, used least recently, went to make room.
        assert_eq!(cache.get(&Path::new(r"C:\many").join("0"), "x"), None);
        assert_eq!(cache.get(&Path::new(r"C:\many").join("1"), "x"), Some(BIG));
    }

    #[test]
    fn partial_when_a_folder_inside_was_unreadable() {
        let measured = Measured {
            bytes: 5,
            unreadable: 1,
            ..Measured::default()
        };
        assert!(FolderSize::from(measured).partial);
        assert!(!FolderSize::from(Measured::default()).partial);
    }
}
