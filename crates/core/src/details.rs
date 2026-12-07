//! What the details pane describes (Phase 1 task 15): the one selected item, several selected items
//! with their totals, or (with nothing selected) the folder being shown.
//!
//! Everything comes from the listing already in memory, so working it out never touches the disk.
//! Sizes add up files only: a folder's own size needs reading everything inside it, which comes
//! with folder sizes in Phase 4.

use crate::entry::Entry;

/// How many folders and files a group of items holds, and how big its files are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Folders, and links that open as folders.
    pub folders: usize,
    /// Everything else.
    pub files: usize,
    /// The files' sizes added together (folders not included).
    pub file_bytes: u64,
}

impl Totals {
    /// The totals of `entries`.
    pub fn of<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        entries.into_iter().fold(Self::default(), |mut t, entry| {
            if entry.opens_as_folder() {
                t.folders += 1;
            } else {
                t.files += 1;
                t.file_bytes = t.file_bytes.saturating_add(entry.size);
            }
            t
        })
    }
}

/// What the details pane is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject<'a> {
    /// Nothing selected: the folder being shown, with the totals of the items on screen.
    Folder(Totals),
    /// Exactly one item selected.
    Item(&'a Entry),
    /// Several items selected, with their totals.
    Many(Totals),
}

/// What to describe, given the rows on screen and the selected row numbers.
pub fn subject(rows: &[Entry], selected: impl IntoIterator<Item = usize>) -> Subject<'_> {
    let mut picked = selected.into_iter().filter_map(|row| rows.get(row));
    let Some(first) = picked.next() else {
        return Subject::Folder(Totals::of(rows));
    };
    match picked.next() {
        None => Subject::Item(first),
        Some(second) => Subject::Many(Totals::of([first, second].into_iter().chain(picked))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryKind;

    fn rows() -> Vec<Entry> {
        let mut link = Entry::dir("Linked");
        link.kind = EntryKind::Link;
        vec![
            Entry::dir("Photos"),
            link,
            Entry::file("a.txt", 100),
            Entry::file("b.pdf", 2048),
        ]
    }

    #[test]
    fn nothing_selected_describes_the_folder() {
        let rows = rows();
        assert_eq!(
            subject(&rows, []),
            Subject::Folder(Totals {
                folders: 2,
                files: 2,
                file_bytes: 2148,
            })
        );
        assert_eq!(subject(&[], []), Subject::Folder(Totals::default()));
    }

    #[test]
    fn one_selected_describes_that_item() {
        let rows = rows();
        assert_eq!(subject(&rows, [3]), Subject::Item(&rows[3]));
    }

    #[test]
    fn several_selected_are_totalled() {
        let rows = rows();
        assert_eq!(
            subject(&rows, [0, 2, 3]),
            Subject::Many(Totals {
                folders: 1,
                files: 2,
                file_bytes: 2148,
            })
        );
    }

    #[test]
    fn rows_that_no_longer_exist_are_ignored() {
        let rows = rows();
        assert_eq!(subject(&rows, [2, 99]), Subject::Item(&rows[2]));
        assert!(matches!(subject(&rows, [99]), Subject::Folder(_)));
    }

    #[test]
    fn huge_sizes_dont_overflow() {
        let big = [Entry::file("a", u64::MAX), Entry::file("b", 5)];
        assert_eq!(Totals::of(&big).file_bytes, u64::MAX);
    }
}
