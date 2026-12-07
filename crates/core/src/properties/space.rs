//! Where a folder's space goes (the Properties card, Phase 4 task 6): each folder directly
//! inside it measured with everything inside it, plus the files lying directly in it.
//!
//! [`measure`] reads the disk through [`Fs`], so it runs on a helper thread; it reports a
//! [`Tally`] after each folder inside, so the card can fill in while a big folder is counted.
//! [`rows`] turns a tally into what the card draws: the biggest folders, then the rest grouped.
//! Links inside are counted as one item and never followed (as [`crate::measure`] does).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::entry::EntryKind;
use crate::fs::{Fs, FsError};
use crate::measure::{self, Measured};

/// One folder directly inside the folder measured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Its name, as shown.
    pub name: String,
    /// Where it is (to open it from the card).
    pub path: PathBuf,
    /// What it holds, itself included as one folder.
    pub measured: Measured,
}

/// What's been counted so far in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// The folders inside measured so far, biggest first.
    pub folders: Vec<Part>,
    /// The files (and links) lying directly in the folder.
    pub loose: Measured,
    /// Everything counted so far, the folder itself not counted.
    pub total: Measured,
    /// Folders inside still to measure (0 once it's done).
    pub waiting: usize,
}

impl Tally {
    /// Whether every folder inside has been measured.
    pub fn is_done(&self) -> bool {
        self.waiting == 0
    }

    fn add_folder(&mut self, part: Part) {
        self.total.add(part.measured);
        self.waiting = self.waiting.saturating_sub(1);
        let at = self
            .folders
            .partition_point(|p| p.measured.bytes >= part.measured.bytes);
        self.folders.insert(at, part);
    }
}

/// Measures the folder `dir`: `report` hears the tally once the folder's own list is read, then
/// after each folder inside. `Ok(None)` if `stop` was set first; an error if `dir` itself can't
/// be read (folders inside that can't be read are counted as unreadable, as in
/// [`measure::item`]).
pub fn measure(
    dir: &Path,
    fs: &dyn Fs,
    stop: &AtomicBool,
    mut report: impl FnMut(&Tally),
) -> Result<Option<Tally>, FsError> {
    let children = fs.read_dir(dir)?;
    let mut tally = Tally::default();
    let mut folders = Vec::new();
    for child in children {
        if child.kind == EntryKind::Dir {
            folders.push(child);
        } else if let Some(measured) = measure::item(dir, &child, fs, stop) {
            tally.loose.add(measured);
            tally.total.add(measured);
        }
    }
    tally.waiting = folders.len();
    report(&tally);
    for folder in folders {
        let Some(measured) = measure::item(dir, &folder, fs, stop) else {
            return Ok(None);
        };
        tally.add_folder(Part {
            path: folder.path_in(dir),
            name: folder.name,
            measured,
        });
        report(&tally);
    }
    Ok(Some(tally))
}

/// What a row of the card's "where the space goes" list stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// One folder inside (a click opens it).
    Folder { name: String, path: PathBuf },
    /// The smaller folders, grouped: how many.
    OtherFolders(usize),
    /// The files lying directly in the folder: how many.
    Loose(u64),
}

/// A row of the "where the space goes" list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub bytes: u64,
    /// Its share of everything counted, 0 to 1 (for the bar).
    pub share: f32,
}

/// The rows for `tally`: up to `biggest` folders, biggest first, then the other folders grouped
/// in one row, then the files lying directly in the folder (rows with nothing in them left out).
pub fn rows(tally: &Tally, biggest: usize) -> Vec<Row> {
    let total = tally.total.bytes;
    let share = |bytes: u64| {
        if total == 0 {
            0.0
        } else {
            (bytes as f64 / total as f64) as f32
        }
    };
    let mut rows: Vec<Row> = tally
        .folders
        .iter()
        .take(biggest)
        .map(|part| Row {
            kind: RowKind::Folder {
                name: part.name.clone(),
                path: part.path.clone(),
            },
            bytes: part.measured.bytes,
            share: share(part.measured.bytes),
        })
        .collect();
    let others = tally.folders.get(biggest..).unwrap_or_default();
    if !others.is_empty() {
        let bytes = others
            .iter()
            .fold(0u64, |sum, p| sum.saturating_add(p.measured.bytes));
        rows.push(Row {
            kind: RowKind::OtherFolders(others.len()),
            bytes,
            share: share(bytes),
        });
    }
    if tally.loose.files > 0 {
        rows.push(Row {
            kind: RowKind::Loose(tally.loose.files),
            bytes: tally.loose.bytes,
            share: share(tally.loose.bytes),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::fake::FakeFs;

    fn sample() -> FakeFs {
        let fs = FakeFs::new();
        fs.add_file(r"C:\p\videos\a.mp4", 600)
            .add_file(r"C:\p\videos\trip\b.mp4", 300)
            .add_file(r"C:\p\photos\c.jpg", 50)
            .add_dir(r"C:\p\empty")
            .add_file(r"C:\p\notes.txt", 40)
            .add_file(r"C:\p\todo.txt", 10);
        fs
    }

    #[test]
    fn folders_inside_are_measured_biggest_first_with_the_loose_files() {
        let fs = sample();
        let stop = AtomicBool::new(false);
        let tally = measure(Path::new(r"C:\p"), &fs, &stop, |_| {})
            .unwrap()
            .unwrap();
        let names: Vec<&str> = tally.folders.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["videos", "photos", "empty"]);
        assert_eq!(tally.folders[0].measured.bytes, 900);
        assert_eq!(tally.folders[0].path, Path::new(r"C:\p\videos"));
        assert_eq!((tally.loose.files, tally.loose.bytes), (2, 50));
        // Everything inside: 5 files, 4 folders (videos, trip, photos, empty), 1,000 bytes.
        assert_eq!(
            (tally.total.files, tally.total.folders, tally.total.bytes),
            (5, 4, 1000)
        );
        assert!(tally.is_done());
    }

    #[test]
    fn the_tally_is_reported_as_it_grows() {
        let fs = sample();
        let stop = AtomicBool::new(false);
        let mut heard = Vec::new();
        measure(Path::new(r"C:\p"), &fs, &stop, |t| {
            heard.push((t.waiting, t.total.bytes));
        })
        .unwrap();
        // First the loose files with three folders to go, then one report per folder.
        assert_eq!(heard.len(), 4);
        assert_eq!(heard[0], (3, 50));
        assert_eq!(heard[3], (0, 1000));
    }

    #[test]
    fn stopping_gives_nothing_and_an_unreadable_folder_is_an_error() {
        let fs = sample();
        let stop = AtomicBool::new(false);
        let result = measure(Path::new(r"C:\p"), &fs, &stop, |_| {
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(result, Ok(None));

        fs.fail(r"C:\locked", FsError::AccessDenied);
        let stop = AtomicBool::new(false);
        let result = measure(Path::new(r"C:\locked"), &fs, &stop, |_| {});
        assert_eq!(result, Err(FsError::AccessDenied));
    }

    #[test]
    fn rows_show_the_biggest_then_group_the_rest() {
        let fs = sample();
        let stop = AtomicBool::new(false);
        let tally = measure(Path::new(r"C:\p"), &fs, &stop, |_| {})
            .unwrap()
            .unwrap();
        let rows = rows(&tally, 1);
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0].kind,
            RowKind::Folder {
                name: "videos".into(),
                path: r"C:\p\videos".into()
            }
        );
        assert!((rows[0].share - 0.9).abs() < 1e-6);
        // photos and the empty folder, together.
        assert_eq!(rows[1].kind, RowKind::OtherFolders(2));
        assert_eq!(rows[1].bytes, 50);
        assert_eq!(rows[2].kind, RowKind::Loose(2));
        assert_eq!(rows[2].bytes, 50);
    }

    #[test]
    fn an_empty_folder_has_no_rows_and_no_shares() {
        let fs = FakeFs::new();
        fs.add_dir(r"C:\e");
        let stop = AtomicBool::new(false);
        let tally = measure(Path::new(r"C:\e"), &fs, &stop, |_| {})
            .unwrap()
            .unwrap();
        assert!(rows(&tally, 5).is_empty());
        fs.add_dir(r"C:\f\inner");
        let tally = measure(Path::new(r"C:\f"), &fs, &stop, |_| {})
            .unwrap()
            .unwrap();
        let rows = rows(&tally, 5);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].share.abs() < f32::EPSILON);
    }
}
