//! Which operations may run now (Phase 3 task 8): **one queue per destination drive**. Two copies
//! onto the same USB stick only slow each other down, so the second waits for the first; a copy
//! to another drive runs alongside.
//!
//! On top of that, an operation never starts while an earlier one (running or waiting) touches
//! any of the same places: copying a folder that's being moved elsewhere, or copying out of a
//! folder that's still being filled. It waits its turn instead, whatever drive it's for, so
//! operations that share items always happen in the order they were asked for.
//!
//! An operation is queued **before it's planned**, from its [`Request`]: it's planned (and the
//! user asked about names already taken) only once its turn comes, so the answer is about the
//! folder as it is then, not as it was before the operations ahead of it changed it.
//!
//! Plain logic: [`Queues`] is told what was added and what finished, and says what may start.

use std::path::{Component, Path, PathBuf, Prefix};

use super::paths;
use super::plan::Request;
use crate::recycle_bin::Recycled;

/// The drive an operation's queue belongs to: "C:", or `\\server\share` for a network place
/// (lower case, so it compares as Windows does).
pub fn drive_key(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                format!("{}:", char::from(letter).to_ascii_uppercase())
            }
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
                r"\\{}\{}",
                server.to_string_lossy().to_lowercase(),
                share.to_string_lossy().to_lowercase()
            ),
            _ => prefix.as_os_str().to_string_lossy().to_lowercase(),
        },
        Some(other) => other.as_os_str().to_string_lossy().to_lowercase(),
        None => String::new(),
    }
}

/// The drive queue a request waits in: the drive a copy, move or extraction carries items to. Other
/// changes (renames, new items, the Recycle Bin) don't wear a drive out, so they're in no drive
/// queue: a rename never waits behind a long copy, only behind work on the same items.
pub fn queue_of(request: &Request) -> Option<String> {
    match request {
        Request::Copy { dest, .. }
        | Request::Move { dest, .. }
        | Request::Extract { dest, .. }
        | Request::Compress { dest, .. } => Some(drive_key(dest)),
        // All on one side of a comparison, so on one drive.
        Request::CopyEach { items } => items.first().map(|(_, into)| drive_key(into)),
        _ => None,
    }
}

/// The drive a request works on (where items go, or where the changed ones are), for showing.
pub fn drive_of(request: &Request) -> String {
    let place: Option<&Path> = match request {
        Request::Copy { dest, .. }
        | Request::Move { dest, .. }
        | Request::Shortcuts { dest, .. }
        | Request::Extract { dest, .. }
        | Request::Compress { dest, .. } => Some(dest),
        Request::CopyEach { items } => items.first().map(|(_, into)| into.as_path()),
        Request::Rename { item, .. } => Some(item),
        Request::RenameMany { items } => items.first().map(|(item, _)| item.as_path()),
        Request::NewFolder { parent, .. }
        | Request::NewFile { parent, .. }
        | Request::MoveToNewFolder { parent, .. } => Some(parent),
        Request::Recycle { items }
        | Request::Delete { items }
        | Request::SetMark { items, .. }
        | Request::Unblock { items } => items.first().map(PathBuf::as_path),
        Request::Restore { items } => items.first().map(|i| i.original_folder.as_path()),
        Request::Purge { items } => items.first().map(|i| i.stored.as_path()),
    };
    place.map(drive_key).unwrap_or_default()
}

/// Every item a request reads or changes: what it copies, moves, renames or removes, and where
/// its items arrive (by their own names: a "keep both" name is new, so nobody else's).
pub fn touched(request: &Request) -> Vec<PathBuf> {
    match request {
        Request::Copy { sources, dest } | Request::Move { sources, dest } => sources
            .iter()
            .cloned()
            .chain(
                sources
                    .iter()
                    .filter_map(|s| s.file_name().map(|name| dest.join(name))),
            )
            .collect(),
        Request::CopyEach { items } => items
            .iter()
            .flat_map(|(item, into)| {
                let arrives = item.file_name().map(|name| into.join(name));
                [item.clone()].into_iter().chain(arrives)
            })
            .collect(),
        Request::Rename { item, name } => {
            let renamed = item.parent().map(|p| p.join(name));
            [item.clone()].into_iter().chain(renamed).collect()
        }
        Request::RenameMany { items } => items
            .iter()
            .flat_map(|(item, name)| {
                let renamed = item.parent().map(|p| p.join(name));
                [item.clone()].into_iter().chain(renamed)
            })
            .collect(),
        Request::NewFolder { parent, name } | Request::NewFile { parent, name } => {
            vec![parent.join(name)]
        }
        Request::Recycle { items }
        | Request::Delete { items }
        | Request::SetMark { items, .. }
        | Request::Unblock { items } => items.clone(),
        // Where each item goes back to.
        Request::Restore { items } => items.iter().map(Recycled::original_path).collect(),
        // Where Windows keeps them.
        Request::Purge { items } => items.iter().map(|i| i.stored.clone()).collect(),
        // The items, and the new folder (everything arrives inside it).
        Request::MoveToNewFolder {
            sources,
            parent,
            name,
        } => sources.iter().cloned().chain([parent.join(name)]).collect(),
        Request::Extract {
            archive,
            staged,
            names,
            dest,
            ..
        } => [archive.clone(), staged.clone()]
            .into_iter()
            .chain(names.iter().map(|name| dest.join(name)))
            .collect(),
        // Read only, but none of them may be moved away meanwhile.
        Request::Compress {
            items,
            staged,
            name,
            dest,
        } => items
            .iter()
            .cloned()
            .chain([staged.clone(), dest.join(name)])
            .collect(),
        // The items are only read, but a shortcut waits for a move of its item to finish. A whole
        // drive or share can't be moved, so it never waits for the work on it.
        Request::Shortcuts { items, dest } => items
            .iter()
            .filter(|item| item.parent().is_some())
            .cloned()
            .chain(
                items
                    .iter()
                    .map(|item| dest.join(super::names::shortcut_name(item, 1))),
            )
            .collect(),
    }
}

/// Whether two operations share any place: one path is the same as the other, or inside it.
pub fn overlaps(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter().any(|x| {
        b.iter()
            .any(|y| paths::is_within(x, y) || paths::is_within(y, x))
    })
}

/// One operation in [`Queues`].
#[derive(Clone, Debug)]
struct Job<I> {
    id: I,
    queue: Option<String>,
    touched: Vec<PathBuf>,
    running: bool,
}

/// Why an operation hasn't started yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waits<I> {
    /// An earlier operation is going to the same drive.
    SameDrive(I),
    /// An earlier operation (for another drive) touches some of the same places.
    SameItems(I),
}

/// The operations not finished yet, in the order they were asked for.
#[derive(Clone, Debug)]
pub struct Queues<I> {
    jobs: Vec<Job<I>>,
}

impl<I> Default for Queues<I> {
    fn default() -> Self {
        Self { jobs: Vec::new() }
    }
}

impl<I: Clone + PartialEq> Queues<I> {
    /// Adds an operation at the end, in the drive queue `queue` if any (from [`queue_of`]),
    /// touching these items (from [`touched`]).
    pub fn add(&mut self, id: I, queue: Option<String>, touched: Vec<PathBuf>) {
        self.jobs.push(Job {
            id,
            queue,
            touched,
            running: false,
        });
    }

    /// Takes an operation out: it finished, or was cancelled while it waited.
    pub fn remove(&mut self, id: &I) {
        self.jobs.retain(|j| &j.id != id);
    }

    /// Marks every operation that may start now as running, and gives them in order.
    pub fn start_ready(&mut self) -> Vec<I> {
        let mut started = Vec::new();
        for n in 0..self.jobs.len() {
            if !self.jobs[n].running && self.waits(n).is_none() {
                self.jobs[n].running = true;
                started.push(self.jobs[n].id.clone());
            }
        }
        started
    }

    /// Why the operation `id` hasn't started, or `None` if it's running (or not here).
    pub fn waits_for(&self, id: &I) -> Option<Waits<I>> {
        let n = self.jobs.iter().position(|j| &j.id == id)?;
        if self.jobs[n].running {
            return None;
        }
        self.waits(n)
    }

    /// What stops the operation at `n` from starting: the first earlier one going to the same
    /// drive, or else the first earlier one sharing places with it.
    fn waits(&self, n: usize) -> Option<Waits<I>> {
        let job = &self.jobs[n];
        let earlier = &self.jobs[..n];
        if let Some(e) = earlier
            .iter()
            .find(|e| job.queue.is_some() && e.queue == job.queue)
        {
            return Some(Waits::SameDrive(e.id.clone()));
        }
        earlier
            .iter()
            .find(|e| overlaps(&e.touched, &job.touched))
            .map(|e| Waits::SameItems(e.id.clone()))
    }

    /// Whether the operation `id` is running.
    pub fn is_running(&self, id: &I) -> bool {
        self.jobs.iter().any(|j| &j.id == id && j.running)
    }

    /// Whether any operation, running or waiting, reads or changes something on `drive` (as
    /// [`drive_key`] writes it: "E:"). A drive isn't ejected while one does.
    pub fn uses_drive(&self, drive: &str) -> bool {
        self.jobs
            .iter()
            .any(|j| j.touched.iter().any(|path| drive_key(path) == drive))
    }

    /// Whether nothing is waiting or running.
    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    fn copy(from: &str, to_folder: &str) -> Request {
        Request::Copy {
            sources: vec![p(from)],
            dest: p(to_folder),
        }
    }

    fn add(queues: &mut Queues<u32>, id: u32, request: &Request) {
        queues.add(id, queue_of(request), touched(request));
    }

    #[test]
    fn drives_are_named_the_windows_way() {
        assert_eq!(drive_key(Path::new(r"e:\Backup\a.txt")), "E:");
        assert_eq!(drive_key(Path::new(r"\\?\C:\x")), "C:");
        assert_eq!(drive_key(Path::new(r"\\NAS\Photos\2024")), r"\\nas\photos");
        assert_eq!(
            drive_key(Path::new(r"\\?\UNC\NAS\Photos\x")),
            r"\\nas\photos"
        );
    }

    #[test]
    fn copies_into_several_folders_wait_like_any_copy() {
        let across = Request::CopyEach {
            items: vec![
                (p(r"C:\a\x"), p(r"E:\b")),
                (p(r"C:\a\sub\y"), p(r"E:\b\sub")),
            ],
        };
        assert_eq!(queue_of(&across).as_deref(), Some("E:"));
        let places = touched(&across);
        assert!(places.contains(&p(r"C:\a\sub\y")) && places.contains(&p(r"E:\b\sub\y")));
    }

    #[test]
    fn only_copies_and_moves_queue_by_drive() {
        assert_eq!(
            queue_of(&copy(r"C:\a", r"E:\Backup")).as_deref(),
            Some("E:")
        );
        let recycle = Request::Recycle {
            items: vec![p(r"D:\old")],
        };
        assert_eq!(queue_of(&recycle), None);
        assert_eq!(drive_of(&recycle), "D:");
        let rename = Request::Rename {
            item: p(r"F:\x\a.txt"),
            name: "b.txt".to_owned(),
        };
        assert_eq!(touched(&rename), vec![p(r"F:\x\a.txt"), p(r"F:\x\b.txt")]);
        assert_eq!(
            touched(&copy(r"C:\a", r"E:\Backup")),
            vec![p(r"C:\a"), p(r"E:\Backup\a")]
        );
    }

    #[test]
    fn a_rename_waits_only_for_work_on_the_same_items() {
        let mut queues = Queues::default();
        add(&mut queues, 1, &copy(r"D:\films", r"C:\Videos"));
        let elsewhere = Request::Rename {
            item: p(r"C:\Videos\old.mp4"),
            name: "new.mp4".to_owned(),
        };
        let inside = Request::Rename {
            item: p(r"C:\Videos\films\a.mp4"),
            name: "b.mp4".to_owned(),
        };
        add(&mut queues, 2, &elsewhere);
        add(&mut queues, 3, &inside);
        assert_eq!(queues.start_ready(), vec![1, 2]);
        assert_eq!(queues.waits_for(&3), Some(Waits::SameItems(1)));
    }

    #[test]
    fn the_same_drive_waits_and_other_drives_run_alongside() {
        let mut queues = Queues::default();
        add(&mut queues, 1, &copy(r"C:\photos", r"E:\Backup"));
        add(&mut queues, 2, &copy(r"C:\raw", r"E:\Archive"));
        add(&mut queues, 3, &copy(r"C:\work", r"D:\Work"));
        assert_eq!(queues.start_ready(), vec![1, 3]);
        assert_eq!(queues.waits_for(&2), Some(Waits::SameDrive(1)));
        assert_eq!(queues.waits_for(&1), None);
        assert!(queues.start_ready().is_empty(), "nothing new may start");
        queues.remove(&1);
        assert_eq!(queues.start_ready(), vec![2]);
        queues.remove(&2);
        queues.remove(&3);
        assert!(queues.is_empty());
    }

    #[test]
    fn shared_items_wait_whatever_the_drive() {
        let mut queues = Queues::default();
        // A folder is moved to E:, then something inside it is copied to D:.
        let moving = Request::Move {
            sources: vec![p(r"C:\photos")],
            dest: p(r"E:\"),
        };
        add(&mut queues, 1, &moving);
        add(&mut queues, 2, &copy(r"c:\PHOTOS\beach.jpg", r"D:\"));
        // Unrelated work for F: is not held up by the one waiting.
        add(&mut queues, 3, &copy(r"C:\music", r"F:\"));
        assert_eq!(queues.start_ready(), vec![1, 3]);
        assert_eq!(queues.waits_for(&2), Some(Waits::SameItems(1)));
        queues.remove(&1);
        assert_eq!(queues.start_ready(), vec![2]);
    }

    #[test]
    fn copying_out_of_a_folder_still_being_filled_waits() {
        let mut queues = Queues::default();
        add(&mut queues, 1, &copy(r"C:\a", r"E:\Backup"));
        add(&mut queues, 2, &copy(r"E:\Backup\a", r"D:\"));
        assert_eq!(queues.start_ready(), vec![1]);
        assert_eq!(queues.waits_for(&2), Some(Waits::SameItems(1)));
    }

    #[test]
    fn a_later_job_never_jumps_ahead_of_an_earlier_waiting_one() {
        let mut queues = Queues::default();
        add(&mut queues, 1, &copy(r"C:\a", r"E:\"));
        add(&mut queues, 2, &copy(r"C:\b", r"E:\"));
        // 3 goes to C: but writes into the folder 2 (still waiting) copies from.
        add(&mut queues, 3, &copy(r"D:\x", r"C:\b"));
        assert_eq!(queues.start_ready(), vec![1]);
        assert_eq!(queues.waits_for(&3), Some(Waits::SameItems(2)));
    }

    #[test]
    fn a_cancelled_waiting_job_lets_the_next_one_go() {
        let mut queues = Queues::default();
        add(&mut queues, 1, &copy(r"C:\a", r"E:\x"));
        add(&mut queues, 2, &copy(r"C:\b", r"E:\y"));
        add(&mut queues, 3, &copy(r"C:\c", r"E:\z"));
        assert_eq!(queues.start_ready(), vec![1]);
        queues.remove(&2);
        assert_eq!(queues.waits_for(&3), Some(Waits::SameDrive(1)));
        queues.remove(&1);
        assert_eq!(queues.start_ready(), vec![3]);
        assert!(queues.is_running(&3));
    }

    #[test]
    fn a_drive_is_in_use_while_work_reads_or_writes_it() {
        let mut queues = Queues::default();
        assert!(!queues.uses_drive("E:"));
        // Copying from the stick (waiting or running) uses it, as does copying onto it.
        add(&mut queues, 1, &copy(r"e:\photos", r"C:\Backup"));
        add(&mut queues, 2, &copy(r"C:\a", r"F:"));
        assert!(queues.uses_drive("E:"));
        assert!(queues.uses_drive("F:"));
        assert!(queues.uses_drive("C:"));
        assert!(!queues.uses_drive("D:"));
        queues.remove(&1);
        assert!(!queues.uses_drive("E:"));
        assert!(queues.uses_drive("F:"));
    }
}
