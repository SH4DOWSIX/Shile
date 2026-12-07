//! Checking finished copies against their originals (Phase 6 task 7, off until turned on).
//!
//! After a run, [`verify`] goes through every item it copied, folders at any depth, and compares
//! each file's contents with its original's, byte for byte. It **only reads**: a copy that doesn't
//! match is reported ([`Problem`]) and left where it is, for the user to decide about.
//!
//! - The copy is read from the drive itself, not from what Windows still has in memory
//!   ([`Contents::copy`]): otherwise it would only prove that Windows remembers the original.
//! - Links are left out: they hold nothing of their own.
//! - A file changed since it was copied isn't a bad copy: it's told apart by its date, which a copy
//!   takes over from its original.
//! - Nor is something put into an original folder once the copying had begun: it was never copied.
//! - It can be paused and stopped like the copy before it ([`Progress`]).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::plan::Plan;
use super::run::{Outcome, Report};
use super::{Action, Progress};
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};
use crate::measure::Measured;
use crate::same_time::is_later;

/// How much of each file is compared at a time.
const CHUNK: usize = 4 << 20;

/// Opens files to compare: Windows in the app, bytes in memory in tests.
pub trait Contents {
    /// What's in an original.
    fn original(&self, path: &Path) -> Result<Box<dyn Read>, FsError>;
    /// What's in a copy, as the drive holds it.
    fn copy(&self, path: &Path) -> Result<Box<dyn Read>, FsError>;
    /// The kind of error a failed read was.
    fn error(&self, error: std::io::Error) -> FsError {
        error.into()
    }
}

/// How checking went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// Files found to be exactly like their originals.
    pub matching: u64,
    /// What isn't, or couldn't be checked.
    pub problems: Vec<Problem>,
    /// Stopped before everything was checked.
    pub stopped: bool,
}

impl Checked {
    /// Whether everything was checked and matches.
    pub fn all_match(&self) -> bool {
        self.problems.is_empty() && !self.stopped
    }
}

/// One copy that isn't known to match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub original: PathBuf,
    pub copy: PathBuf,
    pub why: Mismatch,
}

/// Why a copy isn't known to match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// Its contents aren't the original's.
    Differs,
    /// Nothing is where the copy should be.
    Missing,
    /// It isn't in the copy, because it was only made once the copying had begun.
    AddedSince,
    /// The two differ, but one of them was changed after copying.
    ChangedSince,
    /// The copy can't be read.
    CopyUnreadable(FsError),
    /// The original can't be read (any more), so there's nothing to compare with.
    OriginalUnreadable(FsError),
}

impl Mismatch {
    /// Whether copying the item again may put it right.
    pub fn worth_copying_again(&self) -> bool {
        matches!(
            self,
            Self::Differs | Self::Missing | Self::CopyUnreadable(_)
        )
    }
}

/// Checks everything `report` says was copied by `plan`, which began at `began`.
pub fn verify(
    plan: &Plan,
    report: &Report,
    began: SystemTime,
    fs: &dyn Fs,
    contents: &dyn Contents,
    progress: &dyn Progress,
) -> Checked {
    let mut checked = Checked::default();
    let pairs: Vec<(&Path, &Path)> = plan
        .steps
        .iter()
        .zip(&report.outcomes)
        .filter_map(|(step, outcome)| match (&step.action, outcome) {
            (Action::Copy { from, .. }, Outcome::Done(to)) => Some((from.as_path(), to.as_path())),
            _ => None,
        })
        .collect();
    if pairs.is_empty() {
        return checked;
    }
    // Added up first, so the card can say how far it has got.
    let mut total = Measured::default();
    let counted = walk(&pairs, fs, progress, &mut |found| {
        if let Found::File { size, .. } = found {
            total.files += 1;
            total.bytes = total.bytes.saturating_add(size);
        }
    });
    if counted {
        progress.checking(total);
    }
    let finished = counted
        && walk(&pairs, fs, progress, &mut |found| match found {
            Found::Trouble(problem) => {
                let why = added_or(problem.why, &problem.original, began, fs);
                checked.problems.push(Problem { why, ..problem });
            }
            Found::File {
                original,
                copy,
                size,
            } => {
                progress.check_file(size);
                match compare(&original, &copy, fs, contents, progress) {
                    Some(Ok(())) => checked.matching += 1,
                    Some(Err(why)) => checked.problems.push(Problem {
                        why: added_or(why, &original, began, fs),
                        original,
                        copy,
                    }),
                    // Stopped part-way: the walk ends as it looks next.
                    None => checked.stopped = true,
                }
            }
        });
    checked.stopped |= !finished;
    checked
}

/// What [`walk`] comes across.
enum Found {
    /// A file to compare with its copy.
    File {
        original: PathBuf,
        copy: PathBuf,
        size: u64,
    },
    /// Something that can't be compared at all.
    Trouble(Problem),
}

/// Goes through the originals of `pairs` at any depth. `false` if it was stopped.
fn walk(
    pairs: &[(&Path, &Path)],
    fs: &dyn Fs,
    progress: &dyn Progress,
    on: &mut dyn FnMut(Found),
) -> bool {
    let trouble = |original: &Path, copy: &Path, why| {
        Found::Trouble(Problem {
            original: original.to_path_buf(),
            copy: copy.to_path_buf(),
            why,
        })
    };
    for (original, copy) in pairs {
        if stop_here(progress) {
            return false;
        }
        let entry = match fs.metadata(original) {
            Ok(entry) => entry,
            Err(e) => {
                on(trouble(original, copy, Mismatch::OriginalUnreadable(e)));
                continue;
            }
        };
        let mut to_look: Vec<(PathBuf, PathBuf, Entry)> =
            vec![(original.to_path_buf(), copy.to_path_buf(), entry)];
        while let Some((original, copy, entry)) = to_look.pop() {
            if stop_here(progress) {
                return false;
            }
            match entry.kind {
                EntryKind::Link => {}
                EntryKind::Dir => {
                    // A folder that didn't arrive is one problem, not one per file in it.
                    match fs.metadata(&copy) {
                        Ok(there) if there.kind == EntryKind::Dir => {}
                        Ok(_) => {
                            on(trouble(&original, &copy, Mismatch::Differs));
                            continue;
                        }
                        Err(e) => {
                            on(trouble(&original, &copy, unreadable_copy(e)));
                            continue;
                        }
                    }
                    match fs.read_dir(&original) {
                        Ok(children) => to_look.extend(children.into_iter().map(|child| {
                            let there = copy.join(child.real_name());
                            (child.path_in(&original), there, child)
                        })),
                        Err(e) => {
                            on(trouble(&original, &copy, Mismatch::OriginalUnreadable(e)));
                        }
                    }
                }
                EntryKind::File => on(Found::File {
                    original,
                    copy,
                    size: entry.size,
                }),
            }
        }
    }
    true
}

/// Waits while paused; says whether to stop.
fn stop_here(progress: &dyn Progress) -> bool {
    progress.hold();
    progress.stopped()
}

fn unreadable_copy(error: FsError) -> Mismatch {
    if error == FsError::NotFound {
        Mismatch::Missing
    } else {
        Mismatch::CopyUnreadable(error)
    }
}

/// `why`, unless the copy is only missing because `original` was made once the copying had begun.
fn added_or(why: Mismatch, original: &Path, began: SystemTime, fs: &dyn Fs) -> Mismatch {
    let made = || fs.metadata(original).ok()?.created;
    if why == Mismatch::Missing && made().is_some_and(|made| made >= began) {
        return Mismatch::AddedSince;
    }
    why
}

/// Compares one file with its copy. `None` if stopped before the end.
fn compare(
    original: &Path,
    copy: &Path,
    fs: &dyn Fs,
    contents: &dyn Contents,
    progress: &dyn Progress,
) -> Option<Result<(), Mismatch>> {
    let mut here = match contents.original(original) {
        Ok(reader) => reader,
        Err(e) => return Some(Err(Mismatch::OriginalUnreadable(e))),
    };
    let mut there = match contents.copy(copy) {
        Ok(reader) => reader,
        Err(e) => return Some(Err(unreadable_copy(e))),
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut done = 0u64;
    loop {
        if stop_here(progress) {
            return None;
        }
        if let Err(e) = fill(&mut here, &mut a) {
            return Some(Err(Mismatch::OriginalUnreadable(contents.error(e))));
        }
        if let Err(e) = fill(&mut there, &mut b) {
            return Some(Err(Mismatch::CopyUnreadable(contents.error(e))));
        }
        if a != b {
            return Some(Err(if changed_since(original, copy, fs) {
                Mismatch::ChangedSince
            } else {
                Mismatch::Differs
            }));
        }
        if a.is_empty() {
            return Some(Ok(()));
        }
        done = done.saturating_add(a.len() as u64);
        progress.check_in_file(done);
    }
}

/// Reads the next [`CHUNK`] into `buffer`; less only at the end.
fn fill(reader: &mut Box<dyn Read>, buffer: &mut Vec<u8>) -> std::io::Result<()> {
    buffer.clear();
    reader.take(CHUNK as u64).read_to_end(buffer).map(drop)
}

/// Whether the dates say one of the two was changed after copying.
fn changed_since(original: &Path, copy: &Path, fs: &dyn Fs) -> bool {
    let date = |path| -> Option<SystemTime> { fs.metadata(path).ok()?.modified };
    let (Some(a), Some(b)) = (date(original), date(copy)) else {
        return false;
    };
    is_later(a, b) || is_later(b, a)
}
