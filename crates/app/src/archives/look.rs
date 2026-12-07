//! Looking at an archive without opening it, and at the files in it without extracting them (Phase 6
//! task 2d): what the preview pane and Quick Look need. Always on a preview thread.
//!
//! - [`contents`]: what an archive holds, as a list.
//! - [`read_start`]: the start of a packed file, unpacked **in memory only** (text, Markdown, SVG).
//! - [`take`]: a packed file as a real one, for what only Windows can show (photos, PDF…). It's a
//!   read-only copy on Shile's shelf ([`super::take_out`]) that goes when the [`Look`] does.
//!
//! A preview is never worth a long wait: each of them gives up after [`PATIENCE`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use shile_core::FsError;
use shile_core::archive::{Inside, Outline};
use shile_core::file_ops::paths;
use shile_formats::archive::{Enough, Problem, Receiver};
use shile_platform::file_ops::staging::Staging;

use super::{browse, password, take_out};
use crate::archives::extract::Trouble;
use crate::operations::Tracker;

/// How long a preview may take to unpack.
const PATIENCE: Duration = Duration::from_secs(4);
/// The most items listed.
const LINES: usize = 5_000;

/// Why there's nothing to see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hidden {
    /// It's locked, and the password isn't known (or isn't right).
    Locked,
    /// It would take too long.
    TooLong,
    Failed(FsError),
}

/// What the archive `at` holds.
pub fn contents(at: &Inside) -> Result<Outline, Hidden> {
    contents_until(at, Instant::now() + PATIENCE)
}

fn contents_until(at: &Inside, until: Instant) -> Result<Outline, Hidden> {
    match browse::glance(at, &mut || Instant::now() < until) {
        Ok(Some(contents)) => Ok(Outline::of(&contents.tree, LINES)),
        Ok(None) => Err(Hidden::TooLong),
        Err(why) => Err(unlisted(at, why)),
    }
}

/// Why the archive's list couldn't be read.
fn unlisted(at: &Inside, why: FsError) -> Hidden {
    match why {
        FsError::Other(_) if password::list_is_locked(&at.archive) => Hidden::Locked,
        why => Hidden::Failed(why),
    }
}

/// Up to `limit` bytes from the start of the file `at` leads to, and whether that's all of it.
pub fn read_start(at: &Inside, limit: usize) -> Result<(Vec<u8>, bool), Hidden> {
    read_start_until(at, limit, Instant::now() + PATIENCE)
}

fn read_start_until(at: &Inside, limit: usize, until: Instant) -> Result<(Vec<u8>, bool), Hidden> {
    let contents = browse::open(at, &mut || Instant::now() < until)
        .map_err(|why| unlisted(at, why))?
        .ok_or(Hidden::TooLong)?;
    let placed = contents.tree.placed().iter();
    let position = placed
        .zip(&contents.positions)
        .find_map(|(item, position)| {
            let item = item.as_ref()?;
            (!item.folder && paths::same(&item.path, &at.inner)).then_some(*position)
        })
        .ok_or(Hidden::Failed(FsError::NotFound))?;
    let mut start = Start {
        position,
        limit,
        until,
        bytes: Vec::new(),
        end: None,
    };
    let went = browse::unpack(at, &mut start);
    match (went, start.end) {
        // Enough of it was read (which stops the rest), or all of it.
        (Ok(()) | Err(Problem::Stopped), Some(end)) => Ok((start.bytes, end == End::Whole)),
        (Err(Problem::Stopped), None) => Err(Hidden::TooLong),
        // The archive changed since it was listed.
        (Ok(()), None) => Err(failed(&Problem::Damaged)),
        (Err(Problem::Locked | Problem::NeedsPassword | Problem::WrongPassword), _) => {
            Err(Hidden::Locked)
        }
        (Err(Problem::Io(e)), _) => Err(Hidden::Failed(e.into())),
        (Err(problem), _) => Err(failed(&problem)),
    }
}

fn failed(problem: &Problem) -> Hidden {
    Hidden::Failed(FsError::Other(problem.to_string()))
}

/// Takes the start of one file.
struct Start {
    position: usize,
    limit: usize,
    until: Instant,
    bytes: Vec<u8>,
    end: Option<End>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Whole,
    /// There's more than was wanted.
    Cut,
}

impl Receiver for Start {
    fn wants(&self, index: usize) -> bool {
        index == self.position
    }

    fn start(&mut self, _: usize) -> Result<(), Enough> {
        Ok(())
    }

    fn piece(&mut self, bytes: &[u8]) -> Result<(), Enough> {
        let room = self.limit - self.bytes.len();
        self.bytes
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
        if bytes.len() > room {
            self.end = Some(End::Cut);
            return Err(Enough);
        }
        if self.stopped() { Err(Enough) } else { Ok(()) }
    }

    fn finish(&mut self) -> Result<(), Enough> {
        self.end = Some(End::Whole);
        Ok(())
    }

    fn stopped(&self) -> bool {
        Instant::now() >= self.until
    }
}

/// A packed file taken out to be looked at; it goes when this does.
pub struct Look {
    path: PathBuf,
    staging: Option<Staging>,
}

impl Look {
    /// Where the copy is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        // Let go on the window's thread, which never touches the disk.
        let staging = self.staging.take();
        let spawned = std::thread::Builder::new()
            .name("clear-look".to_owned())
            .spawn(move || drop(staging));
        if let Err(e) = spawned {
            log::warn!("could not clear a preview's file on its own thread: {e}");
        }
    }
}

/// Takes the file `at` leads to out.
pub fn take(at: &Inside) -> Result<Look, Hidden> {
    let until = Instant::now() + PATIENCE;
    // Its list first, if it has to be read (again): that can take long too.
    browse::open(at, &mut || Instant::now() < until)
        .map_err(|why| unlisted(at, why))?
        .ok_or(Hidden::TooLong)?;
    let tracker = Tracker::until(until);
    match take_out::to_look_at(at, &tracker) {
        Ok((staging, path)) => Ok(Look {
            path,
            staging: Some(staging),
        }),
        Err(Trouble::Password { .. }) => Err(Hidden::Locked),
        Err(Trouble::Stopped) => Err(Hidden::TooLong),
        Err(Trouble::Empty) => Err(Hidden::Failed(FsError::NotFound)),
        Err(Trouble::NoRoom { .. }) => Err(Hidden::Failed(FsError::DiskFull)),
        Err(Trouble::Unreadable { why, .. }) => Err(Hidden::Failed(FsError::Other(why))),
        Err(Trouble::Unwritable(why)) => Err(Hidden::Failed(why)),
    }
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
