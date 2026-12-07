//! Subfolder search (Phase 5 task 3): walking a folder and everything below it, testing each item
//! against a [`Query`] and handing back what's found as it goes.
//!
//! Folders are read **breadth first**, so items near the top show before those deep down. Only
//! listings are read: no file is ever opened (no antivirus scans, no online-only files
//! downloaded). Links and junctions are tested by name like any item but never followed (no
//! loops, nothing counted twice), and items the show switches hide are skipped, hidden folders'
//! contents with them. A folder that can't be read is counted and skipped.
//!
//! [`run`] does the whole job on the calling thread (the app gives it a helper thread): it sends
//! [`Snapshot`]s of everything found so far, sorted, a first one soon after starting and then a few
//! times a second, and a last one marked `done`. A stop flag ends it early (a newer search, the
//! user left). Results are capped ([`MAX_FOUND`], [`MAX_SIMILAR`]) so a search for "a" over a
//! whole drive can't fill the memory.
//!
//! Found items are ordinary [`Entry`]s whose [`Entry::within`] says which folder below the one
//! searched they're in, so the list can open, copy, rename or delete them like any row.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant, SystemTime};

use super::inside::Inside;
use super::matcher::{Facts, Found, ItemMatcher};
use super::order::ResultOrder;
use super::query::Query;
use crate::entry::{Entry, EntryKind};
use crate::format::LocalTime;
use crate::fs::{Fs, FsError};
use crate::visibility::Visibility;

/// The most items matching as typed a search keeps; it stops walking once it has this many.
pub const MAX_FOUND: usize = 50_000;
/// The most similar items a search keeps (it goes on walking for ones matching as typed).
pub const MAX_SIMILAR: usize = 5_000;
/// A search still running after this long sends its first snapshot.
pub(super) const FIRST_SNAPSHOT_AFTER: Duration = Duration::from_millis(60);
/// After the first, snapshots are sent at most this often.
pub(super) const SNAPSHOT_EVERY: Duration = Duration::from_millis(200);

/// What a search needs to know besides the file system.
pub struct Job<'a> {
    /// The folder searched (its own items and everything below it).
    pub root: PathBuf,
    /// What's looked for.
    pub query: &'a Query,
    /// Which items show (hidden items and protected system files follow the switches).
    pub visibility: Visibility,
    /// Now, in local time (for `dm:`).
    pub now: LocalTime,
    /// A moment in local time (only asked when the query has a date filter).
    pub local_time: &'a (dyn Fn(SystemTime) -> Option<LocalTime> + Sync),
    /// The order the results are listed in (asked at each snapshot, so a new sort chosen while
    /// it runs is followed).
    pub order: &'a (dyn Fn() -> ResultOrder + Sync),
}

/// Everything found so far.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Items matching as typed, sorted.
    pub as_typed: Arc<[Entry]>,
    /// Similar items ("Similar results"), sorted.
    pub similar: Arc<[Entry]>,
    /// Folders read so far (the one searched included).
    pub folders: u64,
    /// Folders that couldn't be read (skipped).
    pub unreadable: u64,
    /// How long it has taken so far.
    pub elapsed: Duration,
    /// The search is over (finished, or stopped by the caps).
    pub done: bool,
    /// It stopped early because it had found [`MAX_FOUND`] items.
    pub capped: bool,
    /// The folder searched couldn't be read at all.
    pub error: Option<FsError>,
    /// A search inside files (`content:`): how far it has got.
    pub inside: Option<Inside>,
}

/// What's been gathered while walking.
#[derive(Default)]
struct Gathered {
    as_typed: Vec<Entry>,
    similar: Vec<Entry>,
    folders: u64,
    unreadable: u64,
    capped: bool,
    /// Something was added since the last snapshot.
    changed: bool,
}

/// Takes what a walk finds ([`visit`]).
pub(super) trait Visitor {
    /// An item that matches.
    fn found(&mut self, entry: Entry, how: Found);
    /// A folder has been read, `more` still to come. `false` ends the walk.
    fn folder_read(&mut self, more: bool) -> bool;
    /// A folder couldn't be read and is skipped.
    fn unreadable(&mut self);
}

/// Walks `job`'s folder and everything below it, breadth first, handing what matches to
/// `visitor` (near-misses too if `similar_too`). Ends early when `stop` is set or the visitor
/// says so. An error means the folder searched itself couldn't be read.
pub(super) fn visit(
    job: &Job<'_>,
    fs: &dyn Fs,
    stop: &AtomicBool,
    similar_too: bool,
    visitor: &mut dyn Visitor,
) -> Result<(), FsError> {
    let mut matcher = ItemMatcher::new(job.query, job.now);
    let wants_dates = !job.query.dates.is_empty();
    // Folders still to read: each one's path and where it is below the root.
    let mut queue: VecDeque<(PathBuf, Option<Arc<Path>>)> = VecDeque::new();
    queue.push_back((job.root.clone(), None));
    while let Some((folder, within)) = queue.pop_front() {
        if stop.load(AtomicOrdering::Relaxed) {
            return Ok(());
        }
        let children = match fs.read_dir(&folder) {
            Ok(children) => children,
            Err(e) if within.is_none() => return Err(e),
            Err(_) => {
                visitor.unreadable();
                continue;
            }
        };
        let folder_text = folder.to_string_lossy();
        for mut child in children {
            if !job.visibility.shows(&child) {
                continue;
            }
            let modified = if wants_dates {
                child.modified.and_then(job.local_time)
            } else {
                None
            };
            let facts = Facts {
                name: &child.name,
                folder: &folder_text,
                is_dir: child.opens_as_folder(),
                size: (child.kind == EntryKind::File).then_some(child.size),
                modified,
            };
            let found = matcher.check(&facts, similar_too);
            // Real folders are read in turn; links never are.
            if child.kind == EntryKind::Dir {
                let below: Arc<Path> = match &within {
                    Some(within) => within.join(child.real_name()).into(),
                    None => Path::new(&child.real_name()).into(),
                };
                // Its `within` isn't set yet, so this is its path in `folder`.
                queue.push_back((child.path_in(&folder), Some(below)));
            }
            if let Some(how) = found {
                child.within.clone_from(&within);
                visitor.found(child, how);
            }
        }
        if !visitor.folder_read(!queue.is_empty()) {
            break;
        }
    }
    Ok(())
}

/// A name search's visitor: gathers what's found and sends snapshots of it now and then.
struct Sender<'a> {
    gathered: Gathered,
    started: Instant,
    next_snapshot: Instant,
    order: &'a (dyn Fn() -> ResultOrder + Sync),
    send: &'a mut dyn FnMut(Snapshot),
}

impl Sender<'_> {
    fn snapshot(&mut self, done: bool, error: Option<FsError>) {
        let order = (self.order)();
        let gathered = &mut self.gathered;
        order.sort(&mut gathered.as_typed);
        order.sort(&mut gathered.similar);
        gathered.changed = false;
        (self.send)(Snapshot {
            as_typed: gathered.as_typed.as_slice().into(),
            similar: gathered.similar.as_slice().into(),
            folders: gathered.folders,
            unreadable: gathered.unreadable,
            elapsed: self.started.elapsed(),
            done,
            capped: gathered.capped,
            error,
            inside: None,
        });
    }
}

impl Visitor for Sender<'_> {
    fn found(&mut self, entry: Entry, how: Found) {
        let gathered = &mut self.gathered;
        match how {
            Found::AsTyped => gathered.as_typed.push(entry),
            Found::Similar if gathered.similar.len() < MAX_SIMILAR => gathered.similar.push(entry),
            Found::Similar => return,
        }
        gathered.changed = true;
    }

    fn folder_read(&mut self, more: bool) -> bool {
        self.gathered.folders += 1;
        if self.gathered.as_typed.len() >= MAX_FOUND {
            self.gathered.as_typed.truncate(MAX_FOUND);
            self.gathered.capped = true;
            return false;
        }
        let now = Instant::now();
        if now >= self.next_snapshot && more {
            self.next_snapshot = now + SNAPSHOT_EVERY;
            if self.gathered.changed {
                self.snapshot(false, None);
            }
        }
        true
    }

    fn unreadable(&mut self) {
        self.gathered.unreadable += 1;
    }
}

/// Runs the search `job` over `fs`, sending snapshots to `send` until it's done or `stop` is
/// set. A stopped search sends nothing more (not even a last snapshot).
pub fn run(job: &Job<'_>, fs: &dyn Fs, stop: &AtomicBool, send: &mut dyn FnMut(Snapshot)) {
    let started = Instant::now();
    let mut sender = Sender {
        gathered: Gathered::default(),
        started,
        next_snapshot: started + FIRST_SNAPSHOT_AFTER,
        order: job.order,
        send,
    };
    let walked = visit(job, fs, stop, job.query.can_be_similar(), &mut sender);
    if !stop.load(AtomicOrdering::Relaxed) {
        sender.snapshot(true, walked.err());
    }
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
