//! The whole-PC name index in the running app (Phase 5 task 5): one list of every name per
//! internal drive ([`shile_core::search::index`]), kept current while Shile runs, used by the
//! whole-PC search and by subfolder searches on a covered drive (task 5c).
//!
//! Nothing happens while the index is off (the default; Settings ▸ Search turns it on). When it's
//! on, each covered drive gets its own helper thread at background priority, so the window never
//! waits and the PC never feels slow. Each thread first starts watching the whole drive (one
//! watcher thread serves them all), then runs the drive's keeper
//! ([`shile_core::search::index::keeper`]): load the saved list
//! (`%APPDATA%\Shile\index\C.index`, S10) and catch up on what changed since from Windows' change
//! journal, or read the drive; follow its changes, and save just those now and then (`C.changes`).
//! Every new state reaches [`SearchIndex`], whose lists searches use.
//!
//! Turning the index off, or changing the drive ticks, stops every helper and (if it's still on)
//! starts them again for the drives now covered; "Rebuild now" does the same, reading each drive
//! afresh while its saved list keeps answering. A new set of helpers waits for the old ones to
//! end first, so two never write the same saved list. When Shile closes, each helper saves its last
//! changes; GPUI waits for that, but never longer than a moment (200 ms).
//!
//! Only internal drives are covered: never USB disks, cards, discs or network drives (S7).
//! Nothing here changes any file but the saved lists and their changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription};
use parking_lot::Mutex;
use shile_core::changes::WatchEvent;
use shile_core::data_folder::app_data_dir;
use shile_core::search::index::{
    IndexChoice, Journal, KeepJob, LiveIndex, Progress, Report, Timing, keeper, store,
};
use shile_platform::Watcher;
use shile_platform::change_journal::ChangeJournal;
use shile_platform::listing::WindowsFs;

use crate::settings;
use crate::strings::search::IndexSummary;
use crate::strings::search::settings::{self as text, DriveLine};

/// The most folders a drive has read at once while building.
const MAX_READING_THREADS: usize = 8;

/// Stops a set of helpers, at once rather than at their next look.
#[derive(Clone, Default)]
struct Stop {
    asked: Arc<AtomicBool>,
    /// Each running keeper's way in, to wake it.
    keepers: Arc<Mutex<Vec<Sender<WatchEvent>>>>,
}

impl Stop {
    fn ask(&self) {
        self.asked.store(true, Ordering::Relaxed);
        for keeper in self.keepers.lock().drain(..) {
            // It may have ended already.
            if keeper.send(WatchEvent::Changes(Vec::new())).is_err() {}
        }
    }
}

/// What's happening with one drive's list.
#[derive(Clone, Debug, Default)]
pub enum DriveStatus {
    /// Loading the saved list.
    #[default]
    Loading,
    /// Reading the drive (any list already there keeps answering).
    Reading(Progress),
    /// The list matches the drive and its changes are followed.
    Current,
    /// The list may have missed changes; it's brought up to date shortly.
    Stale,
    /// Watching the drive stopped (the reason); tried again in a minute.
    Unwatched(String),
    /// The drive couldn't be read (the reason, for Settings ▸ Search).
    Failed(String),
}

/// One drive's list and what's happening with it.
#[derive(Clone, Debug, Default)]
pub struct DriveState {
    /// The list searches use, once there is one.
    pub index: Option<Arc<LiveIndex>>,
    /// What's happening.
    pub status: DriveStatus,
}

impl DriveState {
    fn take(&mut self, report: Report) {
        self.status = match report {
            Report::Ready(index) => {
                self.index = Some(index);
                return;
            }
            Report::Loading => DriveStatus::Loading,
            Report::Reading(progress) => DriveStatus::Reading(progress),
            Report::Current => DriveStatus::Current,
            Report::Stale => DriveStatus::Stale,
            Report::Unwatched(reason) => DriveStatus::Unwatched(reason),
            Report::Failed(reason) => DriveStatus::Failed(reason),
        };
    }

    /// How many items its list holds (0 before there is one).
    pub fn items(&self) -> usize {
        self.index.as_ref().map_or(0, |live| live.list().len())
    }

    /// Its line in Settings ▸ Search.
    pub fn line(&self) -> String {
        let line = match &self.status {
            DriveStatus::Loading => DriveLine::Loading,
            DriveStatus::Reading(progress) => DriveLine::Reading(progress.items),
            DriveStatus::Current => DriveLine::Current,
            DriveStatus::Stale => DriveLine::CatchingUp,
            DriveStatus::Unwatched(why) | DriveStatus::Failed(why) => {
                DriveLine::Trouble(why.clone())
            }
        };
        text::drive_line(self.items(), &line)
    }
}

/// Every covered drive's list.
pub struct SearchIndex {
    drives: BTreeMap<char, DriveState>,
    /// The PC's internal drives (the ones Settings ▸ Search offers), once known.
    internal: Option<Vec<char>>,
    /// The choice the helpers running now follow.
    choice: IndexChoice,
    /// Stops the helpers running now.
    stop: Stop,
    /// The number of the helpers running now: reports from older ones are dropped.
    generation: u64,
    /// The thread that started the helpers running now; it ends once they all have.
    running: Option<JoinHandle<()>>,
    _on_settings: Subscription,
}

struct GlobalIndex(Entity<SearchIndex>);

impl Global for GlobalIndex {}

impl SearchIndex {
    /// Creates the app-wide index and, if it's turned on, starts keeping it (`at_sign_in`: no drive
    /// is read for the first few minutes).
    pub fn init(at_sign_in: bool, cx: &mut App) {
        let entity = cx.new(|cx| {
            // The switch or the drive ticks changed: start again for what's chosen now.
            let on_settings = settings::observe(cx, |index: &mut Self, cx| {
                if settings::current(cx).search_index != index.choice {
                    index.restart(false, Timing::default(), cx);
                }
            });
            Self {
                drives: BTreeMap::new(),
                internal: None,
                choice: IndexChoice::default(),
                stop: Stop::default(),
                generation: 0,
                running: None,
                _on_settings: on_settings,
            }
        });
        cx.set_global(GlobalIndex(entity.clone()));
        entity.update(cx, |index, cx| {
            index.find_internal_drives(cx);
            if settings::current(cx).search_index.on {
                let timing = if at_sign_in {
                    Timing::after_sign_in()
                } else {
                    Timing::default()
                };
                index.restart(false, timing, cx);
            }
        });
        // The last changes are saved as the helpers stop. GPUI waits for this, up to 200 ms.
        cx.on_app_quit(move |cx| {
            let running = entity.update(cx, |index, _| {
                index.stop.ask();
                index.running.take()
            });
            let background = cx.background_executor().clone();
            async move {
                if let Some(running) = running {
                    background
                        .spawn(async move {
                            if running.join().is_err() {
                                log::error!("the search index helpers panicked");
                            }
                        })
                        .await;
                }
            }
        })
        .detach();
    }

    /// The app-wide index.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalIndex>().0.clone()
    }

    /// "Rebuild now" (Settings ▸ Search): reads every covered drive afresh; the saved lists
    /// keep answering meanwhile.
    pub fn rebuild(cx: &mut App) {
        Self::global(cx).update(cx, |index, cx| index.restart(true, Timing::default(), cx));
    }

    /// Whether the index is on.
    pub fn is_on(&self) -> bool {
        self.choice.on
    }

    /// Whether any drive is being read now.
    pub fn is_reading(&self) -> bool {
        self.drives
            .values()
            .any(|drive| matches!(drive.status, DriveStatus::Reading(_)))
    }

    /// What it's doing, in short (the search panel's Whole PC line).
    pub fn summary(&self) -> IndexSummary {
        let mut summary = IndexSummary {
            on: self.choice.on,
            ..IndexSummary::default()
        };
        for (&letter, drive) in &self.drives {
            summary.items += drive.items();
            match &drive.status {
                DriveStatus::Reading(progress) if summary.reading.is_none() => {
                    summary.reading = Some((letter, progress.items));
                }
                DriveStatus::Stale => summary.catching_up = true,
                DriveStatus::Unwatched(_) | DriveStatus::Failed(_) => summary.trouble.push(letter),
                _ => {}
            }
        }
        summary
    }

    /// The drives with a list to search, and the covered drives with none yet (for the status
    /// bar).
    pub fn coverage(&self) -> (Vec<char>, Vec<char>) {
        let (ready, waiting): (Vec<_>, Vec<_>) = self
            .drives
            .iter()
            .partition(|(_, drive)| drive.index.is_some());
        (
            ready.into_iter().map(|(&l, _)| l).collect(),
            waiting.into_iter().map(|(&l, _)| l).collect(),
        )
    }

    /// Each covered drive's state, by letter.
    pub fn drives(&self) -> &BTreeMap<char, DriveState> {
        &self.drives
    }

    /// The PC's internal drives, once known.
    pub fn internal(&self) -> Option<&[char]> {
        self.internal.as_deref()
    }

    /// Every list there is now, one per drive (for the whole-PC search).
    pub fn lists(&self) -> Vec<Arc<LiveIndex>> {
        self.drives
            .values()
            .filter_map(|drive| drive.index.clone())
            .collect()
    }

    /// The list that can answer a search of `folder` and below: its drive's, while it matches
    /// the drive (not while it may have missed changes, or is being read again).
    pub fn current_list_for(&self, folder: &Path) -> Option<Arc<LiveIndex>> {
        // The index knows an archive, not what's in it.
        if crate::archives::inside(folder) {
            return None;
        }
        let letter = drive_letter(folder)?;
        let drive = self.drives.get(&letter)?;
        matches!(drive.status, DriveStatus::Current)
            .then(|| drive.index.clone())
            .flatten()
    }

    /// Finds the PC's internal drives on a helper thread (asking each disk takes a moment).
    fn find_internal_drives(&mut self, cx: &mut Context<Self>) {
        let found = cx
            .background_executor()
            .spawn(async { shile_platform::drives::internal() });
        cx.spawn(async move |index, cx| {
            let drives = found.await;
            if index
                .update(cx, |index, cx| {
                    index.internal = Some(drives);
                    cx.notify();
                })
                .is_err()
            {
                log::debug!("the search index closed before its drives were known");
            }
        })
        .detach();
    }

    /// Stops the helpers running now and, if the index is on, starts new ones for the drives
    /// chosen now (`read_now`: each reads its drive afresh, "Rebuild now").
    fn restart(&mut self, read_now: bool, timing: Timing, cx: &mut Context<Self>) {
        self.stop.ask();
        self.stop = Stop::default();
        self.generation += 1;
        self.drives.clear();
        self.choice = settings::current(cx).search_index.clone();
        cx.notify();
        if !self.choice.on {
            // The old helpers end by themselves; kept so the next start waits for them.
            return;
        }
        let previous = self.running.take();
        let choice = self.choice.clone();
        let stop = self.stop.clone();
        let generation = self.generation;
        let (send, mut reports) = mpsc::unbounded::<(char, Report)>();
        let spawned = std::thread::Builder::new()
            .name("search-index".into())
            .spawn(move || {
                // Two sets of helpers must never write the same saved list.
                if let Some(previous) = previous
                    && previous.join().is_err()
                {
                    log::error!("the previous search index helpers panicked");
                }
                run_drives(&choice, read_now, timing, &stop, &send);
            });
        match spawned {
            Ok(handle) => self.running = Some(handle),
            Err(e) => {
                log::error!("could not start the search index: {e}");
                return;
            }
        }
        cx.spawn(async move |index, cx| {
            while let Some((letter, report)) = reports.next().await {
                let stored = index.update(cx, |index, cx| {
                    if index.generation == generation {
                        index.drives.entry(letter).or_default().take(report);
                        cx.notify();
                    }
                });
                if stored.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}

/// The drive letter of `path` (`C:\Users` → C), uppercase.
fn drive_letter(path: &Path) -> Option<char> {
    let text = path.to_str()?;
    let mut chars = text.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    (chars.next() == Some(':')).then(|| letter.to_ascii_uppercase())
}

/// Keeps every drive `choice` covers, each on its own thread, until `stop` is set; returns once
/// they've all ended. Runs on the index's own helper thread.
fn run_drives(
    choice: &IndexChoice,
    read_now: bool,
    timing: Timing,
    stop: &Stop,
    send: &mpsc::UnboundedSender<(char, Report)>,
) {
    let folder = app_data_dir().map(|dir| dir.join("index"));
    let watcher = Watcher::new("watch-index")
        .inspect_err(|e| log::error!("the search index can't watch drives: {e}"))
        .ok()
        .map(Arc::new);
    let mut threads = Vec::new();
    for letter in choice.drives(&shile_platform::drives::internal()) {
        let (send, stop, watcher) = (send.clone(), stop.clone(), watcher.clone());
        let file = folder.as_deref().map(|f| store::file_for(f, letter));
        let spawned = std::thread::Builder::new()
            .name(format!("search-index-{letter}"))
            .spawn(move || {
                shile_platform::background::lower_this_thread();
                keep_drive(
                    letter,
                    file,
                    read_now,
                    timing,
                    watcher.as_deref(),
                    &stop,
                    &|report| {
                        // The app may have closed meanwhile; then nobody needs it.
                        if send.unbounded_send((letter, report)).is_err() {}
                    },
                );
            });
        match spawned {
            Ok(handle) => threads.push(handle),
            Err(e) => log::error!("could not start indexing drive {letter}: {e}"),
        }
    }
    for thread in threads {
        if thread.join().is_err() {
            log::error!("a drive's search index helper panicked");
        }
    }
}

/// Keeps drive `letter`'s list (saved at `file`) current until `stop` is set: watches the whole
/// drive through `watcher` and runs its keeper (`read_now`: read the drive straight away). Runs
/// on the drive's own helper thread.
fn keep_drive(
    letter: char,
    file: Option<PathBuf>,
    read_now: bool,
    timing: Timing,
    watcher: Option<&Watcher>,
    stop: &Stop,
    report: &dyn Fn(Report),
) {
    let root = PathBuf::from(format!("{letter}:\\"));
    let (events_in, events) = std::sync::mpsc::channel::<WatchEvent>();
    stop.keepers.lock().push(events_in.clone());
    let watch = || {
        let events_in = events_in.clone();
        watcher.map(|watcher| {
            watcher.watch_tree(root.clone(), move |event| {
                // The keeper has ended (the index turned off): nothing to do.
                if events_in.send(event).is_err() {}
            })
        })
    };
    // Watching starts before the list is loaded or read, so no change is missed meanwhile.
    let mut handle = watch();
    let mut rewatch = || {
        handle = None;
        handle = watch();
    };
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(MAX_READING_THREADS);
    let journal = ChangeJournal::of(&root);
    let job = KeepJob {
        root: root.clone(),
        volume: shile_platform::drives::serial(&root).unwrap_or(0),
        file,
        threads,
        prepare_thread: &shile_platform::background::lower_this_thread,
        journal: journal.as_ref().map(|journal| journal as &dyn Journal),
        timing,
        read_now,
    };
    keeper::run(&job, &WindowsFs, &events, &mut rewatch, &stop.asked, report);
}
