//! Live folder changes (Phase 1 task 11): what the watcher reports, boiled down to what the list
//! needs.
//!
//! Windows reports each change separately (added, removed, renamed, modified), often many at once
//! during a copy. [`ChangeSet`] gathers a burst into the final picture: which names need their
//! details (re)read, and which are gone. Applying it to a listing happens on a worker thread
//! (`Loader::apply_changes`), never the UI thread.

use std::collections::{BTreeSet, HashSet};

use crate::entry::Entry;
use crate::fs::FsError;
use crate::sort::{FolderBytes, SortOrder};

/// One change as Windows reports it, by item name (inside the watched folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawChange {
    /// An item appeared.
    Added(String),
    /// An item disappeared.
    Removed(String),
    /// An item's size, date or attributes changed.
    Modified(String),
    /// An item was renamed away from this name.
    RenamedFrom(String),
    /// An item was renamed to this name.
    RenamedTo(String),
}

/// What a folder watch reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// Some changes, in the order they happened.
    Changes(Vec<RawChange>),
    /// Too many changes to report one by one: the folder must be re-read.
    Overflow,
    /// Watching stopped (the folder was deleted, the network dropped…).
    Stopped(FsError),
}

/// A burst of changes, reduced to its outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeSet {
    /// Names whose details must be read (new or changed items).
    pub refresh: BTreeSet<String>,
    /// Names that are gone.
    pub remove: BTreeSet<String>,
    /// Re-read the whole folder instead (overflow, or too many changes to be worth merging).
    pub relist: bool,
}

/// Beyond this many names, re-reading the folder is simpler and as quick as merging.
const MERGE_LIMIT: usize = 5000;

impl ChangeSet {
    /// Adds changes in the order they happened: the last word on each name wins.
    pub fn add(&mut self, changes: impl IntoIterator<Item = RawChange>) {
        for change in changes {
            match change {
                RawChange::Added(name) | RawChange::Modified(name) | RawChange::RenamedTo(name) => {
                    self.remove.remove(&name);
                    self.refresh.insert(name);
                }
                RawChange::Removed(name) | RawChange::RenamedFrom(name) => {
                    self.refresh.remove(&name);
                    self.remove.insert(name);
                }
            }
        }
        if self.refresh.len() + self.remove.len() > MERGE_LIMIT {
            self.relist();
        }
    }

    /// Gives up on merging: the folder will be re-read.
    pub fn relist(&mut self) {
        self.refresh.clear();
        self.remove.clear();
        self.relist = true;
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        !self.relist && self.refresh.is_empty() && self.remove.is_empty()
    }
}

/// A sorted listing with `updates` put in (replacing items of the same name) and the names in
/// `gone` taken out, still sorted in `order`. Names compare without case, as Windows does. An
/// item whose name isn't valid Unicode is never matched by name (changes name items as text, and
/// that text would be a lookalike's); changes to such an item make the watcher re-read instead.
pub fn merge(
    entries: &[Entry],
    updates: Vec<Entry>,
    gone: &BTreeSet<String>,
    order: SortOrder,
) -> Vec<Entry> {
    merge_measured(entries, updates, gone, order, &FolderBytes::new())
}

/// [`merge`], folders sorted by their measured sizes in `folders` when the order looks at sizes
/// ([`SortOrder::sort_measured`]).
pub fn merge_measured(
    entries: &[Entry],
    updates: Vec<Entry>,
    gone: &BTreeSet<String>,
    order: SortOrder,
    folders: &FolderBytes,
) -> Vec<Entry> {
    let skip: HashSet<String> = gone
        .iter()
        .map(|n| n.to_lowercase())
        .chain(updates.iter().map(|e| e.name.to_lowercase()))
        .collect();
    let mut merged: Vec<Entry> = entries
        .iter()
        .filter(|e| !(e.has_exact_name() && skip.contains(&e.name.to_lowercase())))
        .cloned()
        .collect();
    merged.extend(updates);
    order.sort_measured(&mut merged, folders);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(changes: Vec<RawChange>) -> ChangeSet {
        let mut s = ChangeSet::default();
        s.add(changes);
        s
    }

    fn names(s: &BTreeSet<String>) -> Vec<&str> {
        s.iter().map(String::as_str).collect()
    }

    #[test]
    fn the_last_change_to_a_name_wins() {
        let s = set(vec![
            RawChange::Added("a".into()),
            RawChange::Removed("a".into()),
            RawChange::Removed("b".into()),
            RawChange::Added("b".into()),
            RawChange::Modified("c".into()),
        ]);
        assert_eq!(names(&s.remove), ["a"]);
        assert_eq!(names(&s.refresh), ["b", "c"]);
    }

    #[test]
    fn a_rename_removes_the_old_name_and_reads_the_new() {
        let s = set(vec![
            RawChange::RenamedFrom("old.txt".into()),
            RawChange::RenamedTo("new.txt".into()),
        ]);
        assert_eq!(names(&s.remove), ["old.txt"]);
        assert_eq!(names(&s.refresh), ["new.txt"]);
    }

    #[test]
    fn merging_adds_replaces_and_removes_keeping_the_order() {
        let entries = vec![
            Entry::dir("Docs"),
            Entry::file("a.txt", 1),
            Entry::file("c.txt", 3),
        ];
        let gone: BTreeSet<String> = ["C.TXT".to_owned()].into();
        let updates = vec![Entry::file("b.txt", 2), Entry::file("a.txt", 10)];
        let merged = merge(&entries, updates, &gone, SortOrder::default());
        let summary: Vec<(&str, u64)> = merged.iter().map(|e| (e.name.as_str(), e.size)).collect();
        assert_eq!(summary, [("Docs", 0), ("a.txt", 10), ("b.txt", 2)]);
    }

    /// Removing or updating the lookalike "a\u{FFFD}" leaves the item whose real name isn't
    /// valid Unicode (shown the same way) alone.
    #[cfg(windows)]
    #[test]
    fn changes_to_a_lookalike_leave_an_odd_name_alone() {
        use std::os::windows::ffi::OsStringExt;
        let odd = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let entries = vec![
            Entry::file("", 1).with_os_name(odd),
            Entry::file("a\u{FFFD}", 2),
        ];
        let gone: BTreeSet<String> = ["a\u{FFFD}".to_owned()].into();
        let merged = merge(&entries, vec![], &gone, SortOrder::default());
        assert_eq!(merged.len(), 1);
        assert!(!merged[0].has_exact_name());
        let updated = merge(
            &entries,
            vec![Entry::file("a\u{FFFD}", 9)],
            &BTreeSet::new(),
            SortOrder::default(),
        );
        let mut sizes: Vec<u64> = updated.iter().map(|e| e.size).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 9]);
    }

    #[test]
    fn a_case_only_rename_keeps_one_item() {
        let entries = vec![Entry::file("readme.md", 1)];
        let mut s = ChangeSet::default();
        s.add(vec![
            RawChange::RenamedFrom("readme.md".into()),
            RawChange::RenamedTo("README.md".into()),
        ]);
        let merged = merge(
            &entries,
            vec![Entry::file("README.md", 1)],
            &s.remove,
            SortOrder::default(),
        );
        let names: Vec<&str> = merged.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["README.md"]);
    }

    #[test]
    fn a_huge_burst_becomes_a_relist() {
        let changes = (0..=MERGE_LIMIT)
            .map(|i| RawChange::Added(format!("f{i}")))
            .collect();
        let s = set(changes);
        assert!(s.relist);
        assert!(s.refresh.is_empty() && s.remove.is_empty());
        assert!(!s.is_empty());
        assert!(ChangeSet::default().is_empty());
    }
}
