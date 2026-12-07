//! Finding an item in a [`NameIndex`] by its path (Phase 5 task 5b). Windows reports a drive's
//! changes by path (`Users\me\notes.txt`), while the index only knows each item's folder, so
//! this keeps the other direction: which items each folder holds.
//!
//! A folder's items sit next to each other in the index (they came in one listing), or in a few
//! runs once changes have been folded in ([`super::live`]). [`Children`] keeps every run, sorted by
//! folder: 12 bytes a run, about one run per folder that holds anything. Names are compared the
//! way Windows does, ignoring case ([`same_name`]).

use std::path::{Component, Path};

use super::{IN_ROOT, ItemId, NameIndex};

/// One folder's run of items: `len` items from `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    folder: ItemId,
    start: ItemId,
    len: u32,
}

/// Which items each folder of one index holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Children {
    /// Sorted by folder, then start.
    runs: Vec<Run>,
}

impl Children {
    /// The folders' items in `index`.
    pub fn of_index(index: &NameIndex) -> Self {
        let parents = &index.parents;
        let mut runs = Vec::new();
        let mut at = 0;
        while let Some(&folder) = parents.get(at) {
            let start = at;
            while parents.get(at) == Some(&folder) {
                at += 1;
            }
            // Item numbers fit in an `ItemId` (the index has fewer than `IN_ROOT` items).
            runs.push(Run {
                folder,
                start: start as ItemId,
                len: (at - start) as u32,
            });
        }
        runs.sort_unstable_by_key(|run| (run.folder, run.start));
        runs.shrink_to_fit();
        Self { runs }
    }

    /// The items directly inside `folder` ([`IN_ROOT`] for the root's own).
    pub fn of(&self, folder: ItemId) -> impl Iterator<Item = ItemId> + '_ {
        let first = self.runs.partition_point(|run| run.folder < folder);
        self.runs[first..]
            .iter()
            .take_while(move |run| run.folder == folder)
            .flat_map(|run| run.start..run.start + run.len)
    }

    /// The memory the table uses, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.runs.capacity() * size_of::<Run>()
    }
}

/// Whether two names are the same to Windows (letter case aside).
pub fn same_name(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

/// The item at `below` (a path below the index's root), skipping items `skip` says are gone.
/// `None` for the root itself, a path that isn't there, or one that isn't plain names.
pub fn find(
    index: &NameIndex,
    children: &Children,
    below: &Path,
    skip: &dyn Fn(ItemId) -> bool,
) -> Option<ItemId> {
    let mut at = IN_ROOT;
    for part in below.components() {
        let Component::Normal(name) = part else {
            return None;
        };
        let name = name.to_str()?;
        at = children
            .of(at)
            .find(|&id| !skip(id) && same_name(index.name(id), name))?;
    }
    (at != IN_ROOT).then_some(at)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::time::UNIX_EPOCH;

    use super::*;
    use crate::fake::FakeFs;
    use crate::search::index::{BuildJob, build};

    fn index_of(fs: &FakeFs) -> NameIndex {
        let job = BuildJob {
            root: PathBuf::from(r"C:\"),
            volume: 1,
            threads: 3,
            prepare_thread: &|| {},
            now: UNIX_EPOCH,
        };
        build(&job, fs, &AtomicBool::new(false), &mut |_| {}).unwrap_or_default()
    }

    #[test]
    fn finds_items_at_every_depth_ignoring_case() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\Docs\Work\Notes.txt", 1)
            .add_file(r"C:\Docs\report.pdf", 2)
            .add_file(r"C:\top.txt", 3);
        let index = index_of(&fs);
        let children = Children::of_index(&index);
        let at = |p: &str| find(&index, &children, Path::new(p), &|_| false);
        for path in [
            r"Docs\Work\Notes.txt",
            r"docs\work\notes.TXT",
            "top.txt",
            "Docs",
        ] {
            let id = at(path).unwrap_or_else(|| panic!("{path} not found"));
            assert!(same_name(
                &index.path_of(id).to_string_lossy(),
                &format!(r"C:\{path}")
            ));
        }
        assert_eq!(at(r"Docs\missing.txt"), None);
        assert_eq!(at(r"top.txt\inside"), None);
        assert_eq!(at(""), None);
        assert_eq!(at(r"..\Docs"), None);
    }

    #[test]
    fn skipped_items_are_not_found_nor_anything_inside_them() {
        let fs = FakeFs::new();
        fs.add_file(r"C:\Docs\a.txt", 1);
        let index = index_of(&fs);
        let children = Children::of_index(&index);
        let docs = find(&index, &children, Path::new("Docs"), &|_| false);
        let skip = |id| Some(id) == docs;
        assert_eq!(
            find(&index, &children, Path::new(r"Docs\a.txt"), &skip),
            None
        );
    }

    #[test]
    fn every_item_is_in_its_folders_list_once() {
        let fs = FakeFs::new();
        for i in 0..20 {
            fs.add_file(format!(r"C:\d{}\e{}\f{i}.txt", i % 3, i % 5), 1);
        }
        let index = index_of(&fs);
        let children = Children::of_index(&index);
        let mut seen = vec![0; index.len()];
        for folder in std::iter::once(IN_ROOT).chain(0..index.len() as ItemId) {
            for child in children.of(folder) {
                assert_eq!(index.parent(child).unwrap_or(IN_ROOT), folder);
                seen[child as usize] += 1;
            }
        }
        assert!(seen.iter().all(|&n| n == 1));
    }

    #[test]
    fn names_compare_like_windows() {
        assert!(same_name("Report.PDF", "report.pdf"));
        assert!(same_name("CAFÉ", "café"));
        assert!(!same_name("a.txt", "b.txt"));
        assert!(!same_name("a", "ab"));
    }
}
