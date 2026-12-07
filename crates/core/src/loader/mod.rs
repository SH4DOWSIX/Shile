//! Background folder loading: listing and sorting happen on a worker thread, never the UI thread
//! (docs/PLAN.md §5.2).
//!
//! - [`Loader`] starts jobs. Each job gets a *generation* number; starting a new one makes every
//!   older job stale, and stale jobs stop reading as soon as they notice.
//! - Workers report [`LoadEvent`]s, tagged with their generation, through a sink the app provides.
//!   A folder that lists quickly sends one `Done`. A big or slow one also sends sorted `Progress`
//!   snapshots, so the first rows show while the rest is still arriving.
//! - [`FolderContents`] is what a screen holds: it applies events and ignores stale ones, so results
//!   from a folder the user has already left can never appear.

mod contents;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::changes::{ChangeSet, merge_measured};
use crate::entry::Entry;
use crate::fs::{Fs, FsError};
use crate::sort::{FolderBytes, SortOrder};

pub use contents::{FolderContents, Status};

/// How many items a worker reads before checking in (staleness, progress).
const BATCH: usize = 512;
/// A folder still loading after this long starts sending progress snapshots.
const FIRST_SNAPSHOT_AFTER: Duration = Duration::from_millis(50);
/// After the first, snapshots are sent at most this often.
const SNAPSHOT_EVERY: Duration = Duration::from_millis(150);

/// What a worker reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadEvent {
    /// Everything found so far, sorted. Only sent while a big or slow folder is still loading.
    Progress(Arc<[Entry]>),
    /// The job finished. `entries` is everything read, sorted. `error` is set if reading failed,
    /// either at once (nothing read) or part-way (some entries read).
    Done {
        /// The listing, sorted.
        entries: Arc<[Entry]>,
        /// Why reading stopped early, if it did.
        error: Option<FsError>,
    },
}

/// A [`LoadEvent`] with the generation of the job that sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tagged {
    /// The job's generation number.
    pub generation: u64,
    /// What happened.
    pub event: LoadEvent,
}

/// Where workers deliver their events. The app forwards them to the UI thread.
pub type Sink = Arc<dyn Fn(Tagged) + Send + Sync>;

/// Gives the measured sizes of the folders in a folder, so sorting by size puts them in order
/// (Phase 4 task 7; `crate::folder_sizes`).
pub type FolderSizes = Arc<dyn Fn(&Path) -> FolderBytes + Send + Sync>;

/// The measured folder sizes in `dir`, if `order` needs them.
fn measured(sizes: Option<&FolderSizes>, dir: &Path, order: SortOrder) -> FolderBytes {
    match sizes {
        Some(sizes) if order.uses_size() => sizes(dir),
        _ => FolderBytes::new(),
    }
}

/// Starts background listing and sorting jobs for one folder view.
pub struct Loader {
    fs: Arc<dyn Fs>,
    sink: Sink,
    /// The generation of the newest job; every other job is stale.
    current: Arc<AtomicU64>,
    /// Where measured folder sizes come from, if they're measured.
    folder_sizes: Option<FolderSizes>,
}

impl Loader {
    /// A loader reading through `fs` and reporting to `sink`.
    pub fn new(fs: Arc<dyn Fs>, sink: Sink) -> Self {
        Self {
            fs,
            sink,
            current: Arc::new(AtomicU64::new(0)),
            folder_sizes: None,
        }
    }

    /// This loader, sorting folders by their sizes from `sizes` when sorting by size.
    pub fn with_folder_sizes(mut self, sizes: FolderSizes) -> Self {
        self.folder_sizes = Some(sizes);
        self
    }

    /// Starts listing `dir`, sorted in `order`. Any older job becomes stale. Returns the new job's
    /// generation, to hand to [`FolderContents::start`].
    pub fn load(&self, dir: PathBuf, order: SortOrder) -> u64 {
        let fs = self.fs.clone();
        let sizes = self.folder_sizes.clone();
        self.spawn(move |job| list(fs.as_ref(), &dir, order, sizes.as_ref(), &job))
    }

    /// Re-sorts an already loaded listing of `dir` in `order` in the background (sorting 100,000
    /// items takes tens of milliseconds, too long for the UI thread). Reports a `Done`. Any older
    /// job becomes stale.
    pub fn resort(&self, dir: PathBuf, entries: Arc<[Entry]>, order: SortOrder) -> u64 {
        let sizes = self.folder_sizes.clone();
        self.spawn(move |job| {
            let mut sorted = entries.to_vec();
            order.sort_measured(&mut sorted, &measured(sizes.as_ref(), &dir, order));
            job.send(LoadEvent::Done {
                entries: sorted.into(),
                error: None,
            });
        })
    }

    /// Merges live changes into a loaded listing of `dir` in the background: reads the details of
    /// new and changed items, drops removed ones, keeps the order. Reports a `Done`. Any older job
    /// becomes stale. (A change set marked `relist` should be a [`Loader::load`] instead.)
    pub fn apply_changes(
        &self,
        dir: PathBuf,
        entries: Arc<[Entry]>,
        changes: ChangeSet,
        order: SortOrder,
    ) -> u64 {
        let fs = self.fs.clone();
        let sizes = self.folder_sizes.clone();
        self.spawn(move |job| {
            let mut gone = changes.remove;
            let mut updates = Vec::with_capacity(changes.refresh.len());
            for name in changes.refresh {
                if job.is_stale() {
                    return;
                }
                match fs.metadata(&dir.join(&name)) {
                    Ok(mut entry) => {
                        entry.name = name;
                        updates.push(entry);
                    }
                    // Gone again already (a temporary file, say).
                    Err(_) => {
                        gone.insert(name);
                    }
                }
            }
            let folders = measured(sizes.as_ref(), &dir, order);
            let merged = merge_measured(&entries, updates, &gone, order, &folders);
            job.send(LoadEvent::Done {
                entries: merged.into(),
                error: None,
            });
        })
    }

    /// Makes every running job stale without starting a new one.
    pub fn cancel(&self) {
        self.current.fetch_add(1, Ordering::AcqRel);
    }

    /// Whether `generation` belongs to the newest job.
    pub fn is_current(&self, generation: u64) -> bool {
        self.current.load(Ordering::Acquire) == generation
    }

    fn new_job(&self) -> Job {
        Job {
            generation: self.current.fetch_add(1, Ordering::AcqRel) + 1,
            current: self.current.clone(),
            sink: self.sink.clone(),
        }
    }

    /// Starts `work` as a new job on its own thread; returns the job's generation.
    fn spawn(&self, work: impl FnOnce(Job) + Send + 'static) -> u64 {
        let job = self.new_job();
        let generation = job.generation;
        let fallback = job.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("load-{}", job.generation))
            .spawn(move || work(job));
        if let Err(e) = spawned {
            log::error!("could not start a loading thread: {e}");
            fallback.send(LoadEvent::Done {
                entries: Arc::new([]),
                error: Some(FsError::Other(format!("could not start loading: {e}"))),
            });
        }
        generation
    }
}

/// A running job: its generation and how to report.
#[derive(Clone)]
struct Job {
    generation: u64,
    current: Arc<AtomicU64>,
    sink: Sink,
}

impl Job {
    fn is_stale(&self) -> bool {
        self.current.load(Ordering::Acquire) != self.generation
    }

    /// Reports an event, unless the job has gone stale meanwhile.
    fn send(&self, event: LoadEvent) {
        if !self.is_stale() {
            (self.sink)(Tagged {
                generation: self.generation,
                event,
            });
        }
    }
}

/// The listing job: read in batches, send sorted snapshots while slow, then the sorted result.
fn list(fs: &dyn Fs, dir: &Path, order: SortOrder, sizes: Option<&FolderSizes>, job: &Job) {
    let started = Instant::now();
    let mut found: Vec<Entry> = Vec::new();
    let mut last_snapshot: Option<Instant> = None;
    let result = fs.read_dir_batched(dir, BATCH, &mut |batch| {
        if job.is_stale() {
            return std::ops::ControlFlow::Break(());
        }
        found.extend(batch);
        let due = match last_snapshot {
            None => started.elapsed() >= FIRST_SNAPSHOT_AFTER,
            Some(at) => at.elapsed() >= SNAPSHOT_EVERY,
        };
        if due {
            order.sort_measured(&mut found, &measured(sizes, dir, order));
            job.send(LoadEvent::Progress(found.as_slice().into()));
            last_snapshot = Some(Instant::now());
        }
        std::ops::ControlFlow::Continue(())
    });
    if job.is_stale() {
        return;
    }
    order.sort_measured(&mut found, &measured(sizes, dir, order));
    job.send(LoadEvent::Done {
        entries: found.into(),
        error: result.err(),
    });
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod timeout_tests;
