//! [`BrowseFs`]: Windows' own folders, and archives as folders. Only reads, always on a helper
//! thread. The last few archives read are remembered (while their size and date stay the same), so
//! going from folder to folder inside one is instant. Of every archive read, only its [`Facts`] are
//! kept: however many are open in tabs, each can still say what it holds.

use std::collections::HashMap;
use std::ffi::OsString;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use shile_core::archive::{Inside, Item, Kind, Tree};
use shile_core::file_ops::paths;
use shile_core::format::LocalTime;
use shile_core::{Entry, Fs, FsError};
use shile_formats::archive::{self as reader, Packing, Problem, Receiver, Stamp, What};
use shile_platform::WindowsFs;

use super::{forget_real_folder, note_listed, note_real_folder, noted_along, password, split};

/// How many archives' contents are remembered.
const REMEMBERED: usize = 4;

/// One archive's contents, and the file they were read from.
struct Known {
    archive: PathBuf,
    packed: u64,
    modified: Option<SystemTime>,
    contents: Arc<Contents>,
}

/// What an archive holds.
pub(super) struct Contents {
    pub tree: Tree,
    /// For each item of the tree (in [`Tree::placed`]'s order), its position in the archive itself,
    /// which also lists links and devices.
    pub positions: Vec<usize>,
}

/// The archives read last, newest at the end.
static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());

/// Every archive read since Shile started (by [`paths::key`]): what it held then, and its date.
static FACTS: Mutex<Option<HashMap<Vec<OsString>, Noted>>> = Mutex::new(None);

/// What's kept of an archive: its facts, and the date its file had.
type Noted = (Facts, Option<SystemTime>);

/// What an archive holds, in numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub files: usize,
    /// The archive file's own size.
    pub packed: u64,
    /// Its files' size, unpacked.
    pub unpacked: u64,
}

/// What the archive `path` leads into holds, once it's been read. Doesn't touch the disk.
pub fn facts(path: &Path) -> Option<Facts> {
    noted(path).map(|(facts, _)| facts)
}

fn noted(path: &Path) -> Option<Noted> {
    let at = split(path)?;
    FACTS
        .lock()
        .as_ref()?
        .get(&paths::key(&at.archive))
        .copied()
}

/// The size and date the archive `path` leads into had when it was read, once it has been: a preview
/// of something in it is of that very archive. Doesn't touch the disk.
pub fn version(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    noted(path).map(|(facts, modified)| (facts.packed, modified))
}

/// Windows' file system, with archives as folders.
#[derive(Clone, Copy, Debug, Default)]
pub struct BrowseFs;

impl Fs for BrowseFs {
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, FsError> {
        let Some(at) = locate(dir)? else {
            let entries = WindowsFs.read_dir(dir)?;
            note_listed(dir, &entries);
            return Ok(entries);
        };
        let contents = open(&at, &mut || true)?.ok_or(FsError::Cancelled)?;
        list(&contents.tree, &at.inner).map(<[Entry]>::to_vec)
    }

    fn read_dir_batched(
        &self,
        dir: &Path,
        batch_size: usize,
        on_batch: &mut dyn FnMut(Vec<Entry>) -> ControlFlow<()>,
    ) -> Result<(), FsError> {
        let Some(at) = locate(dir)? else {
            return WindowsFs.read_dir_batched(dir, batch_size, &mut |batch| {
                note_listed(dir, &batch);
                on_batch(batch)
            });
        };
        // Empty batches while a big one is read: they say it's still going, and hear when the
        // user has left.
        let Some(contents) = open(&at, &mut || on_batch(Vec::new()).is_continue())? else {
            return Ok(());
        };
        for batch in list(&contents.tree, &at.inner)?.chunks(batch_size.max(1)) {
            if on_batch(batch.to_vec()).is_break() {
                break;
            }
        }
        Ok(())
    }

    fn metadata(&self, path: &Path) -> Result<Entry, FsError> {
        match locate(path)? {
            Some(at) if !at.inner.as_os_str().is_empty() => {
                let contents = open(&at, &mut || true)?.ok_or(FsError::Cancelled)?;
                let found = contents.tree.find(&at.inner);
                found.cloned().ok_or(FsError::NotFound)
            }
            _ => WindowsFs.metadata(path),
        }
    }

    fn download_note(&self, path: &Path) -> Result<Option<Vec<u8>>, FsError> {
        WindowsFs.download_note(path)
    }
}

fn list<'a>(tree: &'a Tree, inner: &Path) -> Result<&'a [Entry], FsError> {
    tree.list(inner).ok_or_else(|| match tree.find(inner) {
        Some(_) => FsError::NotADirectory,
        None => FsError::NotFound,
    })
}

/// Where `path` enters an archive, having looked: real folders named like archives are passed over
/// (and noted), and ones noted before are looked at again: an archive may have taken their name.
fn locate(path: &Path) -> Result<Option<Inside>, FsError> {
    for noted in noted_along(path) {
        match WindowsFs.metadata(&noted) {
            Ok(entry) if entry.opens_as_folder() => {}
            Ok(_) | Err(FsError::NotFound) => forget_real_folder(&noted),
            // It can't be looked at now: whatever's wrong is told when it's read.
            Err(_) => {}
        }
    }
    while let Some(at) = split(path) {
        if !WindowsFs.metadata(&at.archive)?.opens_as_folder() {
            return Ok(Some(at));
        }
        note_real_folder(&at.archive);
    }
    Ok(None)
}

/// The archive's contents: as remembered, or read now. `None` if `go_on` said to stop.
pub(super) fn open(
    at: &Inside,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Option<Arc<Contents>>, FsError> {
    let file = WindowsFs.metadata(&at.archive)?;
    let known = remembered(at, &file);
    if known.is_some() {
        return Ok(known);
    }
    let Some(contents) = read(at, go_on)?.map(Arc::new) else {
        return Ok(None);
    };
    let facts = Facts {
        files: contents.tree.files(),
        packed: file.size,
        unpacked: contents.tree.bytes(),
    };
    FACTS
        .lock()
        .get_or_insert_default()
        .insert(paths::key(&at.archive), (facts, file.modified));
    let mut known = KNOWN.lock();
    known.retain(|k| !paths::same(&k.archive, &at.archive));
    if known.len() >= REMEMBERED {
        known.remove(0);
    }
    known.push(Known {
        archive: at.archive.clone(),
        packed: file.size,
        modified: file.modified,
        contents: contents.clone(),
    });
    Ok(Some(contents))
}

/// As [`open`], for a glance: what's read isn't remembered, since going down a folder full of
/// archives would push out the ones the user is inside.
pub(super) fn glance(
    at: &Inside,
    go_on: &mut dyn FnMut() -> bool,
) -> Result<Option<Arc<Contents>>, FsError> {
    let file = WindowsFs.metadata(&at.archive)?;
    match remembered(at, &file) {
        Some(contents) => Ok(Some(contents)),
        None => Ok(read(at, go_on)?.map(Arc::new)),
    }
}

/// The archive's contents from when it was last read, if it's still the same `file`.
fn remembered(at: &Inside, file: &Entry) -> Option<Arc<Contents>> {
    KNOWN.lock().iter().find_map(|k| {
        let same = paths::same(&k.archive, &at.archive)
            && k.packed == file.size
            && k.modified == file.modified;
        same.then(|| k.contents.clone())
    })
}

/// Reads the archive's contents. `None` if `go_on` said to stop.
fn read(at: &Inside, go_on: &mut dyn FnMut() -> bool) -> Result<Option<Contents>, FsError> {
    let key = password::known(&at.archive);
    // Archives come from anywhere: a reader tripping over a damaged one means a damaged archive,
    // not a folder that never answers.
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reader::list(&at.archive, packing(at.kind), key.as_deref(), go_on)
    }));
    let items = match read.unwrap_or(Err(Problem::Damaged)) {
        Ok(items) => items,
        Err(Problem::Stopped) => return Ok(None),
        Err(Problem::Io(e)) => return Err(e.into()),
        Err(problem @ Problem::Locked) => {
            password::note_locked(&at.archive);
            return Err(FsError::Other(problem.to_string()));
        }
        Err(problem) => return Err(FsError::Other(problem.to_string())),
    };
    let (positions, items): (Vec<usize>, Vec<Item>) = items
        .into_iter()
        .enumerate()
        .filter(|(_, item)| item.what != What::Other)
        .map(|(position, item)| {
            let item = Item {
                folder: item.what == What::Folder,
                path: item.path,
                size: item.size,
                modified: item.modified.and_then(moment),
            };
            (position, item)
        })
        .unzip();
    Ok(Some(Contents {
        tree: Tree::build(&items),
        positions,
    }))
}

/// Hands the files `receiver` wants out of the archive to it, unlocked with the password typed for it.
pub(super) fn unpack(at: &Inside, receiver: &mut dyn Receiver) -> Result<(), Problem> {
    let key = password::known(&at.archive);
    // Archives come from anywhere: a reader tripping over a damaged one means a damaged archive.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reader::unpack(&at.archive, packing(at.kind), key.as_deref(), receiver)
    }))
    .unwrap_or(Err(Problem::Damaged))
}

/// How the archive is read.
pub(super) fn packing(kind: Kind) -> Packing {
    match kind {
        Kind::Zip => Packing::Zip,
        Kind::SevenZip => Packing::SevenZip,
        Kind::Tar => Packing::Tar,
        Kind::TarGz => Packing::TarGz,
    }
}

fn moment(stamp: Stamp) -> Option<SystemTime> {
    match stamp {
        Stamp::Moment(at) => Some(at),
        Stamp::Clock {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } => {
            let at = LocalTime {
                year: year.into(),
                month,
                day,
                hour,
                minute,
            };
            shile_platform::time::from_local(at, second)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip holding one file, "in/a.txt" ("hello").
    const ZIP: &[u8] = include_bytes!("test.zip");

    #[test]
    fn an_archive_lists_like_a_folder_and_a_real_folder_stays_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip = dir.path().join("small.zip");
        std::fs::write(&zip, ZIP).expect("written");
        let top = BrowseFs.read_dir(&zip).expect("listed");
        assert_eq!((top.len(), top[0].name.as_str()), (1, "in"));
        assert!(top[0].is_dir());
        let inner = BrowseFs.read_dir(&zip.join("in")).expect("listed");
        assert_eq!((inner[0].name.as_str(), inner[0].size), ("a.txt", 5));
        assert!(inner[0].modified.is_some());
        let a = zip.join("in").join("a.txt");
        assert_eq!(BrowseFs.metadata(&a).map(|e| e.size), Ok(5));
        assert_eq!(BrowseFs.read_dir(&a), Err(FsError::NotADirectory));
        assert_eq!(BrowseFs.read_dir(&zip.join("no")), Err(FsError::NotFound));
        let facts = facts(&zip.join("in")).expect("read by now");
        assert_eq!((facts.files, facts.unpacked), (1, 5));

        let real = dir.path().join("real.zip");
        std::fs::create_dir(&real).expect("made");
        std::fs::write(real.join("b.txt"), "b").expect("written");
        assert_eq!(BrowseFs.read_dir(&real).map(|l| l.len()), Ok(1));
        assert!(!super::super::inside(&real));
    }

    #[test]
    fn a_changed_archive_is_read_again_and_a_broken_one_says_so() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip = dir.path().join("changes.zip");
        std::fs::write(&zip, ZIP).expect("written");
        assert!(BrowseFs.read_dir(&zip).is_ok());
        std::fs::write(&zip, "not a zip at all").expect("written");
        assert!(matches!(BrowseFs.read_dir(&zip), Err(FsError::Other(_))));
        std::fs::remove_file(&zip).expect("removed");
        assert_eq!(BrowseFs.read_dir(&zip), Err(FsError::NotFound));
    }

    #[test]
    fn every_archive_open_can_say_what_it_holds() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zips: Vec<PathBuf> = (0..REMEMBERED * 2)
            .map(|n| dir.path().join(format!("{n}.zip")))
            .collect();
        for zip in &zips {
            std::fs::write(zip, ZIP).expect("written");
            assert!(BrowseFs.read_dir(zip).is_ok());
        }
        for zip in &zips {
            assert_eq!(facts(&zip.join("in")).map(|f| f.files), Some(1));
            assert!(version(zip).is_some());
        }
    }

    #[test]
    fn an_archive_where_a_folder_was_is_an_archive() {
        use super::super::inside;
        let dir = tempfile::tempdir().expect("temp dir");
        let place = dir.path().join("Holiday.zip");
        let folder_then_archive = || {
            std::fs::create_dir(&place).expect("made");
            assert!(BrowseFs.read_dir(&place).is_ok());
            assert!(!inside(&place));
            std::fs::remove_dir(&place).expect("removed");
            std::fs::write(&place, ZIP).expect("written");
        };
        // Gone to directly.
        folder_then_archive();
        assert_eq!(BrowseFs.read_dir(&place).map(|l| l.len()), Ok(1));
        assert!(inside(&place));
        std::fs::remove_file(&place).expect("removed");
        // Seen in its folder, either way of listing it.
        folder_then_archive();
        assert!(BrowseFs.read_dir(dir.path()).is_ok());
        assert!(inside(&place));
        std::fs::remove_file(&place).expect("removed");
        folder_then_archive();
        let listed = BrowseFs.read_dir_batched(dir.path(), 10, &mut |_| ControlFlow::Continue(()));
        assert!(listed.is_ok() && inside(&place));
    }

    #[test]
    fn leaving_stops_the_reading() {
        let dir = tempfile::tempdir().expect("temp dir");
        let zip = dir.path().join("left.zip");
        std::fs::write(&zip, ZIP).expect("written");
        let mut batches = 0;
        let left = BrowseFs.read_dir_batched(&zip, 10, &mut |_| {
            batches += 1;
            ControlFlow::Break(())
        });
        assert_eq!((left, batches), (Ok(()), 1));
    }
}
