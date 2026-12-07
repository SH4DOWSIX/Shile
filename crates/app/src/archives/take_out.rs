//! Taking items straight out of an archive (Phase 6 task 2b-2), to open them with their program,
//! copy them with Ctrl+C or drag them out. They're unpacked ([`super::extract`]) into a folder of
//! Shile's own ([`Shelf`], `%APPDATA%\Shile\unpacked`), and those real files are what Windows and
//! other programs get.
//!
//! - Kept until Shile closes, so a paste still works an hour later, and opening the same file (or
//!   dragging the same items) again needs no unpacking. Only while the archive is the same and nothing
//!   wrote to them; otherwise they're unpacked anew, beside the others.
//! - **Files to open are read-only** ([`For::Opening`]): they're copies, and what's typed into one can't
//!   go back into the archive. This way the program says so and asks where to save.
//! - Files taken out for a **preview** ([`to_look_at`], task 2d) are read-only too, but go again as soon
//!   as the preview does ([`super::look`]).
//! - **A file that was changed all the same is never taken away** ([`shile_platform::file_ops::shelf`]).
//!
//! All of it runs on helper threads, except [`close`].

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use parking_lot::Mutex;
use shile_core::archive::Inside;
use shile_core::archive::picking::Wanted;
use shile_core::file_ops::{Request, paths};
use shile_core::measure::Measured;
use shile_core::{Fs as _, FsError};
use shile_platform::WindowsFs;
use shile_platform::file_ops::shelf::{self, Place, Shelf};
use shile_platform::file_ops::staging::{self, Staging};

use crate::archives::extract::{self, Job, Ready, Trouble};
use crate::operations::Tracker;

/// What items are taken out for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// A file to open with its program.
    Opening,
    /// Items to paste or drop somewhere.
    Carrying,
}

/// Which items, from which archive as it was then.
#[derive(Clone, Debug, PartialEq, Eq)]
struct What {
    archive: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    items: Vec<PathBuf>,
    purpose: For,
}

/// Items taken out before.
struct Taken {
    what: What,
    staging: Staging,
    /// Where they are.
    paths: Vec<PathBuf>,
}

static SHELF: Mutex<Option<Shelf>> = Mutex::new(None);
static TAKEN: Mutex<Vec<Taken>> = Mutex::new(Vec::new());

/// Items to take out, once looked up.
pub enum Found {
    /// They were taken out before: here they are.
    Already(Vec<PathBuf>),
    /// They have to be unpacked.
    Packed(Box<Unpacking>),
}

/// Items ready to be unpacked.
pub struct Unpacking {
    ready: Ready,
    what: What,
    place: Place,
}

/// Where Shile keeps what it takes out, in its data folder.
fn base() -> Option<PathBuf> {
    Some(shile_core::data_folder::app_data_dir()?.join("unpacked"))
}

/// Whether `path` is (in) a folder where Shile keeps what it took out: nothing that stays.
pub fn is_passing(path: &Path) -> bool {
    base().is_some_and(|base| paths::is_within(path, &base))
}

/// Looks up `items` (places inside the archive `from`).
pub fn find(from: &Inside, items: &[PathBuf], purpose: For) -> Result<Found, Trouble> {
    find_in(&base().ok_or_else(nowhere)?, from, items, purpose)
}

fn nowhere() -> Trouble {
    Trouble::Unwritable(FsError::NotFound)
}

fn find_in(base: &Path, from: &Inside, items: &[PathBuf], purpose: For) -> Result<Found, Trouble> {
    let file = WindowsFs
        .metadata(&from.archive)
        .map_err(|e| Trouble::Unreadable {
            file: None,
            why: e.to_string(),
        })?;
    let what = What {
        archive: from.archive.clone(),
        size: file.size,
        modified: file.modified,
        items: items.to_vec(),
        purpose,
    };
    let before = TAKEN
        .lock()
        .iter()
        .find(|t| t.what == what && t.staging.is_untouched())
        .map(|t| t.paths.clone());
    if let Some(paths) = before {
        return Ok(Found::Already(paths));
    }
    let (ready, place) = prepare(base, from, items)?;
    Ok(Found::Packed(Box::new(Unpacking { ready, what, place })))
}

/// Gets `items` ready to be unpacked, with a place on the shelf for them.
fn prepare(base: &Path, from: &Inside, items: &[PathBuf]) -> Result<(Ready, Place), Trouble> {
    // Not held while the archive is read, which can take a while.
    let root = {
        let mut shelf = SHELF.lock();
        if shelf.is_none() {
            *shelf = Some(Shelf::open(base, extract::unique()).map_err(Trouble::Unwritable)?);
        }
        shelf.as_ref().ok_or_else(nowhere)?.root().to_path_buf()
    };
    let ready = extract::get_ready(Job {
        from: from.clone(),
        wanted: Wanted::Items(items.to_vec()),
        dest: root,
        new_folder: false,
    })?;
    let place = SHELF.lock().as_mut().ok_or_else(nowhere)?.place();
    let place = place.map_err(Trouble::Unwritable)?;
    Ok((ready.staged_in(place.folder.clone()), place))
}

/// Unpacks what's ready into its place: where the items are, and the staging that holds them.
fn fill(
    ready: &Ready,
    place: Place,
    read_only: bool,
    tracker: &Tracker,
) -> Result<(Staging, Vec<PathBuf>), Trouble> {
    let mut staging = match extract::unpack(ready, tracker) {
        Ok(staging) => staging,
        Err(why) => {
            place.abandoned();
            return Err(why);
        }
    };
    staging
        .settle(read_only)
        .and_then(|()| place.finished())
        .map_err(Trouble::Unwritable)?;
    Ok((staging, ready.staged_items()))
}

/// Takes the one file `from` leads to out for Windows to make a preview of, for as long as the
/// [`Staging`] given back is kept.
pub(super) fn to_look_at(from: &Inside, tracker: &Tracker) -> Result<(Staging, PathBuf), Trouble> {
    to_look_at_in(&base().ok_or_else(nowhere)?, from, tracker)
}

fn to_look_at_in(
    base: &Path,
    from: &Inside,
    tracker: &Tracker,
) -> Result<(Staging, PathBuf), Trouble> {
    let (ready, place) = prepare(base, from, std::slice::from_ref(&from.inner))?;
    let (staging, paths) = fill(&ready, place, true, tracker)?;
    let path = paths.into_iter().next().ok_or(Trouble::Empty)?;
    Ok((staging, path))
}

impl Unpacking {
    /// How much there is to unpack.
    pub fn total(&self) -> Measured {
        self.ready.total()
    }

    /// What it would be as an extraction, for its card and its place in line.
    pub fn request(&self) -> Request {
        self.ready.request()
    }

    /// Unpacks the items and keeps them; gives where they are.
    pub fn unpack(self, tracker: &Tracker) -> Result<Vec<PathBuf>, Trouble> {
        let read_only = self.what.purpose == For::Opening;
        let (staging, paths) = fill(&self.ready, self.place, read_only, tracker)?;
        TAKEN.lock().push(Taken {
            what: self.what,
            staging,
            paths: paths.clone(),
        });
        Ok(paths)
    }
}

/// Clears what earlier runs of Shile left (files still open in a program as it closed, say).
pub fn clear_leftovers() {
    let spawned = std::thread::Builder::new()
        .name("clear-unpacked".to_owned())
        .spawn(|| {
            if let Some(base) = base() {
                shelf::clear_leftovers(&base);
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not clear earlier unpacked files: {e}");
    }
}

/// Shile is closing: takes away everything taken out, and every temporary folder still there. Items
/// still on the clipboard go from it, as they can't be pasted any more.
pub fn close() {
    let shelf = SHELF.lock().take();
    if let Some(shelf) = &shelf {
        forget_clipboard(shelf.root());
    }
    staging::clear_all();
    TAKEN.lock().clear();
    if let Some(shelf) = shelf {
        shelf.close();
    }
}

fn forget_clipboard(root: &Path) {
    use shile_platform::clipboard;
    // Nothing taken out means nothing of ours on it.
    if TAKEN.lock().is_empty() {
        return;
    }
    let cleared = match clipboard::files() {
        Ok(Some(files)) if files.paths.iter().any(|p| paths::is_within(p, root)) => {
            clipboard::clear_if_unchanged(files.sequence).map(drop)
        }
        Ok(_) => Ok(()),
        Err(e) => Err(e),
    };
    if let Err(e) = cleared {
        log::info!("the clipboard couldn't be looked at while closing: {e}");
    }
}

#[cfg(test)]
#[path = "take_out_tests.rs"]
mod tests;
