//! Making an archive (Phase 6 task 2c). It goes like extracting, the other way round:
//!
//! 1. [`make`], on a helper thread: everything that goes in is found
//!    ([`shile_core::archive::packing`]), then packed into a temporary folder beside where the archive
//!    goes ([`Staging`]), with progress, pause and cancel on the operation's card.
//! 2. The engine moves the finished archive in like any other file ([`Job::request`]): a name taken
//!    meanwhile is asked about, and Ctrl+Z sends the new archive to the Recycle Bin.
//!
//! The originals are only ever read. **All or nothing**: a file that can't be read, a full drive or
//! Cancel means no archive, never one with something missing. Files that are only online (OneDrive)
//! aren't downloaded: it stops and says which.

use std::io::Read as _;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};

use shile_core::FsError;
use shile_core::archive::Kind;
use shile_core::archive::packing::{Effort, Gathered, Going, Ungathered, gather};
use shile_core::file_ops::{Progress as _, Request, unpacked};
use shile_formats::archive::pack::{Giver, NewItem, Squeeze, pack};
use shile_formats::archive::{Enough, Problem, Stamp};
use shile_platform::file_ops::staging::Staging;
use shile_platform::{WindowsFs, file_start, time};

use super::{browse, extract::unique};
use crate::operations::Tracker;

/// An archive to make.
#[derive(Clone)]
pub struct Job {
    /// What goes in.
    pub items: Vec<PathBuf>,
    /// The folder it goes into.
    dest: PathBuf,
    /// Its whole name.
    name: String,
    kind: Kind,
    effort: Effort,
    /// Never logged or saved.
    password: Option<String>,
    /// The temporary folder to make it in.
    staged: PathBuf,
}

/// Why no archive was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// The user stopped it.
    Stopped,
    /// There was nothing but links.
    Empty,
    /// This item couldn't be read.
    Unreadable(PathBuf, FsError),
    /// This file is only online.
    OnlineOnly(PathBuf),
    /// This item's name can't be kept in an archive.
    Unnameable(PathBuf),
    /// The archive couldn't be written.
    Unwritable(FsError),
}

impl Job {
    /// `password`: ignored for a kind that can't be locked.
    pub fn new(
        items: Vec<PathBuf>,
        dest: PathBuf,
        name: String,
        kind: Kind,
        effort: Effort,
        password: String,
    ) -> Self {
        Self {
            items,
            staged: dest.join(unpacked::packing_name(unique())),
            dest,
            name,
            kind,
            effort,
            password: Some(password).filter(|p| kind.can_lock() && !p.is_empty()),
        }
    }

    /// The request that brings in the archive once it's made.
    pub fn request(&self) -> Request {
        Request::Compress {
            items: self.items.clone(),
            staged: self.staged.clone(),
            name: self.name.clone(),
            dest: self.dest.clone(),
        }
    }
}

/// Makes the archive in its temporary folder, which goes once what's given back is dropped (or at
/// once, if anything goes wrong). Also says how many links were left out.
pub fn make(job: &Job, tracker: &Tracker) -> Result<(Staging, usize), Trouble> {
    let go_on = || {
        tracker.hold();
        !tracker.stopped()
    };
    let Gathered {
        items,
        total,
        links,
    } = gather(&job.items, &WindowsFs, &go_on).map_err(|why| match why {
        Ungathered::Stopped => Trouble::Stopped,
        Ungathered::Unreadable(path, e) => Trouble::Unreadable(path, e),
        Ungathered::Unnameable(path) => Trouble::Unnameable(path),
    })?;
    if items.is_empty() {
        return Err(Trouble::Empty);
    }
    tracker.set_total(total);
    let mut staging = Staging::make(&job.staged, None).map_err(Trouble::Unwritable)?;
    staging
        .start(Path::new(&job.name))
        .map_err(Trouble::Unwritable)?;
    let new_items: Vec<NewItem> = items.iter().map(new_item).collect();
    let mut reading = Reading {
        items: &items,
        tracker,
        now: None,
        why: None,
    };
    let squeeze = match job.effort {
        Effort::Faster => Squeeze::Faster,
        Effort::Normal => Squeeze::Normal,
        Effort::Smallest => Squeeze::Smallest,
    };
    let out = staging.file().map_err(Trouble::Unwritable)?;
    // The packers are libraries: one tripping up is a failure to report, not a crash.
    let went = std::panic::catch_unwind(AssertUnwindSafe(|| {
        pack(
            out,
            browse::packing(job.kind),
            squeeze,
            job.password.as_deref(),
            &new_items,
            &mut reading,
        )
    }));
    if let Some(why) = reading.why.take() {
        return Err(why);
    }
    let failed = |why: String| Trouble::Unwritable(FsError::Other(why));
    match went {
        Ok(Ok(())) => {}
        Ok(Err(Problem::Io(e))) => return Err(Trouble::Unwritable(e.into())),
        Ok(Err(other)) => return Err(failed(other.to_string())),
        Err(_) => return Err(failed("packing it went wrong".to_owned())),
    }
    if tracker.stopped() {
        return Err(Trouble::Stopped);
    }
    staging.finish(None).map_err(Trouble::Unwritable)?;
    Ok((staging, links))
}

fn new_item(going: &Going) -> NewItem {
    let clock = going.modified.and_then(time::local_time).and_then(|at| {
        // Time zones differ by whole minutes, so the seconds are the same everywhere.
        let since = going.modified?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Stamp::Clock {
            year: u16::try_from(at.year).ok()?,
            month: at.month,
            day: at.day,
            hour: at.hour,
            minute: at.minute,
            second: u8::try_from(since.as_secs() % 60).ok()?,
        })
    });
    NewItem {
        path: going.to.clone(),
        is_folder: going.is_folder,
        size: going.size,
        modified: going.modified,
        clock,
    }
}

/// Reads the files as the packer asks for them.
struct Reading<'a> {
    items: &'a [Going],
    tracker: &'a Tracker,
    now: Option<Open>,
    /// Why it stopped, if it did.
    why: Option<Trouble>,
}

/// The file being read: which one, its size when it was opened, and how much has been read.
struct Open {
    index: usize,
    file: std::fs::File,
    size: u64,
    read: u64,
}

impl Reading<'_> {
    fn stop(&mut self, why: Trouble) -> Enough {
        self.why = Some(why);
        Enough
    }
}

impl Giver for Reading<'_> {
    fn start(&mut self, index: usize) -> Result<u64, Enough> {
        let path = &self.items[index].from;
        let opened = match file_start::open_whole(path) {
            Ok(Some(file)) => file
                .metadata()
                .map(|about| (about.len(), file))
                .map_err(|e| Trouble::Unreadable(path.clone(), e.into())),
            Ok(None) => Err(Trouble::OnlineOnly(path.clone())),
            Err(e) => Err(Trouble::Unreadable(path.clone(), e)),
        };
        let (size, file) = opened.map_err(|why| self.stop(why))?;
        self.tracker.file_begun(size);
        self.now = Some(Open {
            index,
            file,
            size,
            read: 0,
        });
        Ok(size)
    }

    fn piece(&mut self, into: &mut [u8]) -> Result<usize, Enough> {
        self.tracker.hold();
        if self.tracker.stopped() {
            return Err(self.stop(Trouble::Stopped));
        }
        let Some(open) = &mut self.now else {
            return Err(Enough);
        };
        // A file still being added to (a log) goes in as long as it was when it was opened.
        let left = usize::try_from(open.size - open.read).unwrap_or(usize::MAX);
        if left == 0 {
            return Ok(0);
        }
        let most = into.len().min(left);
        let read = loop {
            match open.file.read(&mut into[..most]) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                other => break other,
            }
        };
        let why = match read {
            Ok(n) if n > 0 => {
                open.read += n as u64;
                self.tracker.in_file(open.read);
                return Ok(n);
            }
            Ok(_) => FsError::Other("it got shorter while it was being read".to_owned()),
            Err(e) => e.into(),
        };
        let path = self.items[open.index].from.clone();
        Err(self.stop(Trouble::Unreadable(path, why)))
    }
}

#[cfg(test)]
#[path = "compress_tests.rs"]
mod tests;
