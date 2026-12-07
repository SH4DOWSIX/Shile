//! The Properties card's background work: everything it shows that means reading the disk, done
//! on helper threads so the window never waits (a network folder, a huge folder, a big file).
//!
//! A [`Gathered`] belongs to one item. Making it starts the work that item needs at once (its
//! entry when the card is about the folder shown, the facts the listing doesn't give, and for a
//! folder, where its space goes); the fingerprint waits until asked. Each piece arrives as an
//! [`Update`] tagged with the item's number, so news about an item the card has moved on from is
//! ignored. Dropping a `Gathered` stops its work. After the card changes the item (a mark, its
//! note), [`Gathered::refresh`] reads its entry and facts again.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use shile_core::properties::{fingerprint, space::Tally};
use shile_core::{Entry, EntryKind, Fs as _, Location};
use shile_platform::WindowsFs;
use shile_platform::file_facts::{self, Facts};

/// How often a long count or fingerprint reports how far it has got.
const REPORT_EVERY: Duration = Duration::from_millis(150);

/// News from a helper thread, for the item numbered `.0`.
pub(super) type Tagged = (u64, Update);

/// One piece of news about the item.
pub(super) enum Update {
    /// The item's own entry was read (the card is about the folder shown).
    Entry(Result<Entry, String>),
    Facts(Facts),
    Space(Space),
    Fingerprint(Fingerprint),
}

/// Where a folder's space goes, as far as it's known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Space {
    /// Not a folder (or not known yet whether it is one).
    NotAsked,
    /// Being counted: what's counted so far.
    Counting(Tally),
    Done(Tally),
    Failed(String),
}

/// A file's fingerprint, as far as it's known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fingerprint {
    NotAsked,
    Working {
        done: u64,
        total: u64,
    },
    Done(String),
    /// An online-only file: reading it would download it.
    NotHere,
    Failed(String),
}

/// What the card knows about one item.
pub(super) struct Gathered {
    /// The item's number: news tagged with another is old.
    pub number: u64,
    /// Where the item is.
    pub path: PathBuf,
    /// The item as a place to go, for a folder (its space rows open the folders inside).
    pub location: Option<Location>,
    /// The item is the folder shown (nothing was focused in the list), not one of its items.
    pub folder_shown: bool,
    /// The item's entry: from the list, or read from the disk for the folder shown.
    pub entry: Option<Result<Entry, String>>,
    pub facts: Option<Facts>,
    pub space: Space,
    pub fingerprint: Fingerprint,
    /// Set to stop this item's work (when the card moves on or closes).
    stop: Arc<AtomicBool>,
    send: UnboundedSender<Tagged>,
}

impl Drop for Gathered {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Gathered {
    /// Starts finding out about the item at `path` (`entry`: its row in the list, or `None` for
    /// the folder shown, read from the disk); news goes to `send`, tagged `number`.
    pub fn start(
        number: u64,
        path: PathBuf,
        location: Option<Location>,
        entry: Option<Entry>,
        send: UnboundedSender<Tagged>,
    ) -> Self {
        let gathered = Self {
            number,
            path,
            location,
            folder_shown: entry.is_none(),
            entry: entry.map(Ok),
            facts: None,
            space: Space::NotAsked,
            fingerprint: Fingerprint::NotAsked,
            stop: Arc::new(AtomicBool::new(false)),
            send,
        };
        gathered.read_on_a_helper();
        gathered
    }

    /// The item's entry, once known.
    pub fn entry(&self) -> Option<&Entry> {
        self.entry.as_ref().and_then(|e| e.as_ref().ok())
    }

    /// Takes in a piece of news about this item.
    pub fn apply(&mut self, update: Update) {
        match update {
            Update::Entry(entry) => self.entry = Some(entry),
            Update::Facts(facts) => self.facts = Some(facts),
            Update::Space(space) => self.space = space,
            Update::Fingerprint(fingerprint) => self.fingerprint = fingerprint,
        }
    }

    /// Starts working out the file's fingerprint (once; a failed one can be tried again).
    pub fn work_out_fingerprint(&mut self) {
        let can_start = matches!(
            self.fingerprint,
            Fingerprint::NotAsked | Fingerprint::Failed(_) | Fingerprint::NotHere
        );
        let Some(total) = self
            .entry()
            .filter(|e| e.kind == EntryKind::File)
            .map(|e| e.size)
        else {
            return;
        };
        if !can_start {
            return;
        }
        self.fingerprint = Fingerprint::Working { done: 0, total };
        let (path, stop, tell) = (self.path.clone(), self.stop.clone(), self.teller());
        spawn("properties-fingerprint", move || {
            let result = fingerprint_of(&path, total, &stop, &tell);
            if let Some(result) = result {
                tell(Update::Fingerprint(result));
            }
        });
    }

    /// Reads the item's entry and facts again (after its marks or note changed), keeping what
    /// else is known (where the space goes, the fingerprint).
    pub fn refresh(&self) {
        let (path, tell) = (self.path.clone(), self.teller());
        spawn("properties-refresh", move || {
            match WindowsFs.metadata(&path) {
                Ok(entry) => {
                    let is_file = entry.kind == EntryKind::File;
                    tell(Update::Entry(Ok(entry)));
                    tell(Update::Facts(file_facts::read(&path, is_file)));
                }
                Err(e) => tell(Update::Entry(Err(e.to_string()))),
            }
        });
    }

    /// Sends news about this item to the card.
    fn teller(&self) -> impl Fn(Update) + Send + 'static {
        let (send, number) = (self.send.clone(), self.number);
        move |update| {
            // The card has closed: nobody needs the news.
            if send.unbounded_send((number, update)).is_err() {}
        }
    }

    /// Reads the entry (if needed), the facts and, for a folder, where its space goes.
    fn read_on_a_helper(&self) {
        let known = self.entry().cloned();
        let (path, stop, tell) = (self.path.clone(), self.stop.clone(), self.teller());
        spawn("properties", move || {
            let entry = match known {
                Some(entry) => entry,
                None => match WindowsFs.metadata(&path) {
                    Ok(entry) => {
                        tell(Update::Entry(Ok(entry.clone())));
                        entry
                    }
                    Err(e) => {
                        tell(Update::Entry(Err(e.to_string())));
                        return;
                    }
                },
            };
            let is_file = entry.kind == EntryKind::File;
            tell(Update::Facts(file_facts::read(&path, is_file)));
            if entry.kind == EntryKind::Dir {
                count_space(&path, &stop, &tell);
            }
        });
    }
}

/// Counts where the folder at `path`'s space goes, telling how it's going now and then.
fn count_space(path: &std::path::Path, stop: &AtomicBool, tell: &impl Fn(Update)) {
    tell(Update::Space(Space::Counting(Tally::default())));
    let mut last = Instant::now();
    let measured = shile_core::properties::space::measure(path, &WindowsFs, stop, |tally| {
        if last.elapsed() >= REPORT_EVERY {
            last = Instant::now();
            tell(Update::Space(Space::Counting(tally.clone())));
        }
    });
    match measured {
        Ok(Some(tally)) => tell(Update::Space(Space::Done(tally))),
        Ok(None) => {} // Stopped: the card has moved on.
        Err(e) => tell(Update::Space(Space::Failed(e.to_string()))),
    }
}

/// Works out the fingerprint of the file at `path` (`total` bytes long), telling how far it has
/// got now and then. `None` if it was stopped.
fn fingerprint_of(
    path: &std::path::Path,
    total: u64,
    stop: &AtomicBool,
    tell: &impl Fn(Update),
) -> Option<Fingerprint> {
    let mut file = match shile_platform::file_start::open_whole(path) {
        Ok(Some(file)) => file,
        Ok(None) => return Some(Fingerprint::NotHere),
        Err(e) => return Some(Fingerprint::Failed(e.to_string())),
    };
    let mut last = Instant::now();
    let worked_out = fingerprint::sha256(&mut file, stop, |done| {
        if last.elapsed() >= REPORT_EVERY {
            last = Instant::now();
            tell(Update::Fingerprint(Fingerprint::Working { done, total }));
        }
    });
    match worked_out {
        Ok(Some(digest)) => Some(Fingerprint::Done(digest)),
        Ok(None) => None,
        Err(e) => Some(Fingerprint::Failed(
            shile_core::FsError::from(e).to_string(),
        )),
    }
}

/// Runs `work` on a helper thread of its own.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        log::error!("couldn't start the Properties card's work: {e}");
    }
}
