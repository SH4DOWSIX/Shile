//! Extracting (Phase 6 task 2b). An extraction goes like this, each part on a helper thread:
//!
//! 1. [`get_ready`]: what's wanted is picked out of the archive's list
//!    ([`shile_core::archive::picking`]), which gives every item a safe place.
//! 2. [`unpack`]: the files are unpacked into a temporary folder in the folder extracted into
//!    ([`Staging`]), with progress, pause and cancel on the operation's card.
//! 3. The engine moves the items in like any others ([`Ready::request`]): names already taken are
//!    asked about, and one Ctrl+Z undoes the lot.
//!
//! **All or nothing**: if anything goes wrong while unpacking (a damaged file, a wrong password, a
//! full drive), nothing arrives and the temporary folder goes. **An archive can't unpack without
//! end**: what it says it holds must fit on the drive before it starts, and a file that turns out
//! any bigger (or smaller) than the archive says counts as damaged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use shile_core::archive::picking::{Picked, Wanted, pick};
use shile_core::archive::{Inside, stem};
use shile_core::file_ops::{Progress, Request, unpacked};
use shile_core::measure::Measured;
use shile_core::{Fs as _, FsError, download_note};
use shile_formats::archive::{Enough, Problem, Receiver};
use shile_platform::WindowsFs;
use shile_platform::file_ops::staging::Staging;

use super::browse;
use crate::operations::Tracker;

/// What to extract, and where to.
#[derive(Clone, Debug)]
pub struct Job {
    /// The archive.
    pub from: Inside,
    pub wanted: Wanted,
    /// The folder to extract into.
    pub dest: PathBuf,
    /// Make a new folder there for it, named after the archive.
    pub new_folder: bool,
}

/// Why nothing was extracted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It's locked; `wrong` if the password tried isn't right.
    Password { wrong: bool },
    /// There's nothing in it to extract.
    Empty,
    /// It wouldn't fit: how much it needs, and how much is free.
    NoRoom { needs: u64, free: u64 },
    /// The user stopped it.
    Stopped,
    /// This file in the archive couldn't be unpacked (the archive as a whole, without a name).
    Unreadable { file: Option<String>, why: String },
    /// It couldn't be written.
    Unwritable(FsError),
}

/// An extraction ready to start.
pub struct Ready {
    job: Job,
    picked: Picked,
    /// For each picked file, by its position in the archive: which one it is.
    files: HashMap<usize, usize>,
    /// The temporary folder to unpack into.
    staged: PathBuf,
}

impl Ready {
    /// How much there is to unpack.
    pub fn total(&self) -> Measured {
        Measured {
            files: self.picked.files.len() as u64,
            folders: self.picked.folders.len() as u64,
            bytes: self.picked.bytes,
            ..Measured::default()
        }
    }

    /// Unpacks into `staged` instead (not made yet).
    pub(super) fn staged_in(self, staged: PathBuf) -> Self {
        Self { staged, ..self }
    }

    /// Where the items that arrive at the top are, once unpacked.
    pub(super) fn staged_items(&self) -> Vec<PathBuf> {
        let top = self.picked.top.iter();
        top.map(|name| self.staged.join(name)).collect()
    }

    /// The request that brings in what was unpacked.
    pub fn request(&self) -> Request {
        Request::Extract {
            archive: self.job.from.archive.clone(),
            staged: self.staged.clone(),
            names: self.picked.top.iter().map(Into::into).collect(),
            dest: self.job.dest.clone(),
            new_folder: self.job.new_folder,
        }
    }
}

/// Picks what `job` wants out of its archive. Reads the disk (a little, if the archive has been
/// listed already).
pub fn get_ready(job: Job) -> Result<Ready, Trouble> {
    let whole = |why: String| Trouble::Unreadable { file: None, why };
    let contents = match browse::open(&job.from, &mut || true) {
        Ok(Some(contents)) => contents,
        Ok(None) => return Err(Trouble::Stopped),
        Err(e) => return Err(whole(e.to_string())),
    };
    let name = job.from.archive.file_name().unwrap_or_default();
    let name = name.to_string_lossy();
    let into = job.new_folder.then(|| stem(&name));
    let picked = pick(&contents.tree, &job.wanted, into);
    if picked.is_empty() {
        return Err(Trouble::Empty);
    }
    let files = picked
        .files
        .iter()
        .enumerate()
        .filter_map(|(n, file)| Some((*contents.positions.get(file.item)?, n)))
        .collect();
    Ok(Ready {
        staged: job.dest.join(unpacked::staging_name(unique())),
        job,
        picked,
        files,
    })
}

/// A number no other extraction has.
pub(super) fn unique() -> u64 {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |d| d.as_secs() ^ u64::from(d.subsec_nanos()) << 20);
    now.wrapping_add(COUNT.fetch_add(1, Ordering::Relaxed))
}

/// Unpacks into the temporary folder, which goes once what's given back is dropped (or at once, if
/// anything goes wrong).
pub fn unpack(ready: &Ready, tracker: &Tracker) -> Result<Staging, Trouble> {
    let needs = ready.picked.bytes;
    if let Some(space) = shile_platform::drives::space(&ready.job.dest)
        && needs > space.free
    {
        return Err(Trouble::NoRoom {
            needs,
            free: space.free,
        });
    }
    let archive = &ready.job.from.archive;
    let mut staging =
        Staging::make(&ready.staged, note_of(archive)).map_err(Trouble::Unwritable)?;
    for folder in &ready.picked.folders {
        if tracker.stopped() {
            return Err(Trouble::Stopped);
        }
        staging.folder(folder).map_err(Trouble::Unwritable)?;
    }
    let mut unpacking = Unpacking {
        ready,
        tracker,
        staging,
        now: None,
        finished: 0,
        why: None,
    };
    let went = browse::unpack(&ready.job.from, &mut unpacking);
    if let Some(why) = unpacking.why.take() {
        return Err(why);
    }
    match went {
        Ok(()) if unpacking.finished == ready.files.len() => Ok(unpacking.staging),
        // The archive changed since it was listed.
        Ok(()) => Err(unpacking.unreadable(&Problem::Damaged)),
        Err(Problem::Stopped) => Err(Trouble::Stopped),
        Err(Problem::NeedsPassword | Problem::Locked) => Err(Trouble::Password { wrong: false }),
        Err(Problem::WrongPassword) => Err(Trouble::Password { wrong: true }),
        Err(problem) => Err(unpacking.unreadable(&problem)),
    }
}

/// The "downloaded from the internet" note on the archive, which everything in it gets too.
fn note_of(archive: &Path) -> Option<Vec<u8>> {
    match WindowsFs.download_note(archive) {
        Ok(note) => note,
        // It has one, too long to carry over: a plain one says the same.
        Err(FsError::Other(why)) if why == download_note::TOO_LONG => {
            Some(b"[ZoneTransfer]\r\nZoneId=3\r\n".to_vec())
        }
        // The drive can't hold notes.
        Err(_) => None,
    }
}

/// Takes the files out of the archive as they come.
struct Unpacking<'a> {
    ready: &'a Ready,
    tracker: &'a Tracker,
    staging: Staging,
    /// The file being unpacked (which of those picked), and how much of it has come.
    now: Option<(usize, u64)>,
    finished: usize,
    /// Why it stopped, if it did so itself.
    why: Option<Trouble>,
}

impl Unpacking<'_> {
    fn stop(&mut self, why: Trouble) -> Enough {
        self.why = Some(why);
        Enough
    }

    fn unreadable(&self, why: &Problem) -> Trouble {
        let file = self.now.and_then(|(n, _)| {
            let name = self.ready.picked.files[n].to.file_name()?;
            Some(name.to_string_lossy().into_owned())
        });
        Trouble::Unreadable {
            file,
            why: why.to_string(),
        }
    }
}

impl Receiver for Unpacking<'_> {
    fn wants(&self, index: usize) -> bool {
        self.ready.files.contains_key(&index)
    }

    fn start(&mut self, index: usize) -> Result<(), Enough> {
        let n = *self.ready.files.get(&index).ok_or(Enough)?;
        let file = &self.ready.picked.files[n];
        self.now = Some((n, 0));
        self.tracker.file_begun(file.size);
        self.staging
            .start(&file.to)
            .map_err(|e| self.stop(Trouble::Unwritable(e)))
    }

    fn piece(&mut self, bytes: &[u8]) -> Result<(), Enough> {
        self.tracker.hold();
        if self.tracker.stopped() {
            return Err(self.stop(Trouble::Stopped));
        }
        let Some((n, so_far)) = self.now else {
            return Err(Enough);
        };
        let so_far = so_far.saturating_add(bytes.len() as u64);
        if so_far > self.ready.picked.files[n].size {
            let why = self.unreadable(&Problem::Damaged);
            return Err(self.stop(why));
        }
        self.now = Some((n, so_far));
        self.staging
            .write(bytes)
            .map_err(|e| self.stop(Trouble::Unwritable(e)))?;
        self.tracker.in_file(so_far);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Enough> {
        let Some((n, came)) = self.now else {
            return Err(Enough);
        };
        let file = &self.ready.picked.files[n];
        if came != file.size {
            let why = self.unreadable(&Problem::Damaged);
            return Err(self.stop(why));
        }
        self.staging
            .finish(file.modified)
            .map_err(|e| self.stop(Trouble::Unwritable(e)))?;
        self.now = None;
        self.finished += 1;
        if self.tracker.stopped() {
            return Err(self.stop(Trouble::Stopped));
        }
        Ok(())
    }

    fn stopped(&self) -> bool {
        self.tracker.hold();
        self.tracker.stopped()
    }
}

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;
