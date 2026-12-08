//! The sidebar's places, shared by the whole app: where Windows keeps the user's main folders,
//! and the drives.
//!
//! Everything is read in the background. The folder paths and the drive list are quick; each
//! drive's name and free space is read on its own helper thread, so a sleeping network drive or an
//! empty DVD drive can't hold up the others (or, ever, the window). Refreshed every 30 seconds so
//! free space stays current.
//!
//! Drives come and go by themselves (Phase 3 task 13): the drive letters in use are checked every
//! second (an instant question that reads no drive), and a change is read at once, then again a
//! few seconds later, once Windows has finished setting a new drive up (its name and size).
//! When drives leave (ejected or pulled out), [`DrivesLeft`] goes out: tabs showing them go Home
//! (owner, 2026-12-04, as Explorer closes its windows on them).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global};
use shile_core::Location;
use shile_core::places::{Drive, DriveKind, KnownFolder, KnownPlace};
use shile_platform::{drives, known_folders};

/// How often drives and free space are re-read.
const REFRESH_EVERY: Duration = Duration::from_secs(30);
/// How often the drive letters in use are checked, so drives plugged in or out show at once.
const LETTERS_EVERY: Duration = Duration::from_secs(1);
/// After drives came or went, how soon they're read again (a new drive's name and size may not
/// be ready the first time).
const AGAIN_AFTER_CHANGE: Duration = Duration::from_secs(3);

/// Drives that have left (by letter): ejected, pulled out, or a disc drive's tray opened.
#[derive(Clone, Debug)]
pub struct DrivesLeft(pub Vec<char>);

impl EventEmitter<DrivesLeft> for Places {}

/// The places, as currently known.
#[derive(Default)]
pub struct Places {
    known_folders: Vec<KnownPlace>,
    drives: Vec<Drive>,
    /// Drives whose details are being read right now (not asked again until that finishes).
    reading: HashSet<char>,
    /// Read everything again at the next check (something changed a drive, an eject say).
    refresh_asked: bool,
}

struct GlobalPlaces(Entity<Places>);

impl Global for GlobalPlaces {}

impl Places {
    /// Creates the app-wide places and starts reading them.
    pub fn init(cx: &mut App) {
        let places = cx.new(|cx| {
            let mut places = Places::default();
            places.keep_fresh(cx);
            places
        });
        cx.set_global(GlobalPlaces(places));
    }

    /// The app-wide places.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalPlaces>().0.clone()
    }

    /// The user's main folders that Windows knows about.
    pub fn known_folders(&self) -> &[KnownPlace] {
        &self.known_folders
    }

    /// The drives, in letter order.
    pub fn drives(&self) -> &[Drive] {
        &self.drives
    }

    /// The drive a location is on, if it's on a lettered drive.
    pub fn drive_of(&self, location: &Location) -> Option<&Drive> {
        let shile_core::navigation::Root::Drive(letter) = location.root() else {
            return None;
        };
        self.drives.iter().find(|d| d.letter == *letter)
    }

    /// Whether `location` is (or might be) across the network: computers, shares, mapped network drives, and
    /// drives not known yet (to be safe: a mapped drive whose server is asleep must never be
    /// treated as a quick local disk).
    pub fn is_network(&self, location: &Location) -> bool {
        match location.root() {
            shile_core::navigation::Root::Server(_)
            | shile_core::navigation::Root::Share { .. } => true,
            shile_core::navigation::Root::Drive(_) => self
                .drive_of(location)
                .is_none_or(|drive| drive.kind == DriveKind::Network),
        }
    }

    /// Says drive `letter` has left although its letter stays (a disc drive whose tray opened).
    pub fn drive_left(&mut self, letter: char, cx: &mut Context<Self>) {
        cx.emit(DrivesLeft(vec![letter]));
    }

    /// Reads the drives again soon (within a second), after something changed one.
    pub fn refresh(&mut self) {
        self.refresh_asked = true;
    }

    /// Reads everything now and then every [`REFRESH_EVERY`], and again at once whenever the
    /// drive letters change ([`LETTERS_EVERY`]) or [`Self::refresh`] asks.
    fn keep_fresh(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut wait = REFRESH_EVERY;
            loop {
                let (letters, quick) = cx
                    .background_executor()
                    .spawn(async { (drives::letters(), (read_known_folders(), drives::list())) })
                    .await;
                if this
                    .update(cx, |places, cx| {
                        places.refresh_asked = false;
                        places.apply_quick(quick, cx);
                    })
                    .is_err()
                {
                    break;
                }
                let read_at = Instant::now();
                loop {
                    cx.background_executor().timer(LETTERS_EVERY).await;
                    if crate::background::until_window(cx).await {
                        // Read all of it again at once: drives may have come and gone.
                        wait = AGAIN_AFTER_CHANGE;
                        break;
                    }
                    let now = cx
                        .background_executor()
                        .spawn(async { drives::letters() })
                        .await;
                    let Ok(asked) = this.read_with(cx, |places, _| places.refresh_asked) else {
                        return;
                    };
                    if now != letters || asked {
                        wait = AGAIN_AFTER_CHANGE;
                        break;
                    }
                    if read_at.elapsed() >= wait {
                        wait = REFRESH_EVERY;
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// Takes the new folder paths and drive list, keeping details already known, and starts
    /// reading each drive's details.
    fn apply_quick(
        &mut self,
        (known_folders, drives): (Vec<KnownPlace>, Vec<Drive>),
        cx: &mut Context<Self>,
    ) {
        self.known_folders = known_folders;
        let old = std::mem::take(&mut self.drives);
        let left = letters_left(&old, &drives);
        if !left.is_empty() {
            cx.emit(DrivesLeft(left));
        }
        self.drives = drives
            .into_iter()
            .map(|fresh| {
                old.iter()
                    .find(|d| {
                        d.letter == fresh.letter
                            && d.kind == fresh.kind
                            && d.share == fresh.share
                            && d.connected == fresh.connected
                    })
                    .cloned()
                    .unwrap_or(fresh)
            })
            .collect();
        let letters: Vec<Drive> = self
            .drives
            .iter()
            .filter(|d| !self.reading.contains(&d.letter))
            .cloned()
            .collect();
        for drive in letters {
            self.read_details(drive, cx);
        }
        cx.notify();
    }

    /// Reads one drive's name and space on its own thread, then updates it.
    fn read_details(&mut self, drive: Drive, cx: &mut Context<Self>) {
        let letter = drive.letter;
        let (sender, receiver) = futures::channel::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name(format!("drive-{letter}"))
            .spawn(move || {
                // The receiver may be gone if the app is closing; nothing to do then.
                if sender.send(drives::details(drive)).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not read drive {letter}: {e}");
            return;
        }
        self.reading.insert(letter);
        cx.spawn(async move |this, cx| {
            let detailed = receiver.await.ok();
            let updated = this.update(cx, |places, cx| {
                places.reading.remove(&letter);
                if let Some(detailed) = detailed
                    // (A network drive may have been connected meanwhile.)
                    && let Some(slot) = places
                        .drives
                        .iter_mut()
                        .find(|d| d.letter == letter && d.connected == detailed.connected)
                {
                    *slot = detailed;
                    cx.notify();
                }
            });
            if updated.is_err() {
                log::debug!("places were dropped while drive {letter} was being read");
            }
        })
        .detach();
    }
}

fn read_known_folders() -> Vec<KnownPlace> {
    KnownFolder::ALL
        .into_iter()
        .filter_map(|folder| {
            let path = known_folders::path(folder)?;
            let location = Location::parse(path.to_str()?, None).ok()?;
            Some(KnownPlace { folder, location })
        })
        .collect()
}

/// The letters in `old` that aren't in `new`. Nothing has left before the first reading (`old`
/// is empty then).
fn letters_left(old: &[Drive], new: &[Drive]) -> Vec<char> {
    old.iter()
        .map(|d| d.letter)
        .filter(|letter| !new.iter().any(|d| d.letter == *letter))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(letter: char) -> Drive {
        Drive {
            letter,
            kind: DriveKind::Removable,
            volume_label: None,
            space: None,
            ejectable: true,
            share: None,
            connected: true,
        }
    }

    #[test]
    fn only_drives_that_were_there_can_leave() {
        let only_c = [drive('C')];
        let all = [drive('C'), drive('D'), drive('H')];
        assert!(letters_left(&[], &only_c).is_empty());
        assert_eq!(letters_left(&all, &only_c), vec!['D', 'H']);
        assert!(letters_left(&only_c, &all).is_empty());
    }
}
