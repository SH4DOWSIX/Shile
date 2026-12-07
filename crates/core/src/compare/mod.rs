//! Comparing two folders (Phase 6 task 6, mockup M1): which items are only on one side, which are
//! newer on one, and what could be copied across.
//!
//! [`pair`] lines up two folders' lists by name, as Windows compares names. Files are judged by
//! size and date only, never by reading them, so "same" means "looks the same". Folders on both
//! sides start as [`Verdict::Pending`]; [`look_inside`] compares what's in them, at any depth. That
//! reads the disk, so it runs on a helper thread and stops when told.
//!
//! [`lines`] turns the pairs into what each of the two lists shows; [`across`] says what copying from
//! one side to the other takes.
//!
//! Nothing here changes a file. [`Copy`] only says what could be copied where: carrying it out is
//! the file operations' job, with their questions (S2) and undo (S3), and nothing is ever suggested
//! for deleting. Links (junctions, symbolic links) are never followed, and what can't be told is
//! [`Verdict::Unsure`], never "same".

pub mod across;
pub mod lines;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as Atomic};
use std::time::SystemTime;

use crate::entry::{Entry, EntryKind};
use crate::file_ops::paths;
use crate::fs::Fs;
use crate::same_time::is_later;
use crate::sort::{self, SortOrder};

/// One of the two folders compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The first folder (left, or top).
    Left,
    /// The second folder (right, or bottom).
    Right,
}

impl Side {
    /// Both, left first.
    pub const BOTH: [Self; 2] = [Self::Left, Self::Right];

    /// The other one.
    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// How an item compares with the one of the same name on the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Only this side has it.
    OnlyIn(Side),
    /// Two files, changed later on this side.
    Newer(Side),
    /// Not the same, and neither is newer: equal dates but another size, or folders with
    /// differences inside.
    Differs,
    /// A file on one side, a folder on the other.
    OtherKind,
    /// The same size and date; for folders, so is everything inside.
    Same,
    /// It can't be told: a link, a file without a date, or a folder that couldn't be read.
    Unsure,
    /// Two folders not looked inside yet.
    Pending,
}

/// A row of the comparison: an item on the left, on the right, or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    left: Option<Entry>,
    right: Option<Entry>,
    /// How the two compare.
    pub verdict: Verdict,
}

impl Pair {
    fn both(left: Entry, right: Entry) -> Self {
        let verdict = judge(&left, &right);
        Self {
            left: Some(left),
            right: Some(right),
            verdict,
        }
    }

    fn only(side: Side, entry: Entry) -> Self {
        let (left, right) = match side {
            Side::Left => (Some(entry), None),
            Side::Right => (None, Some(entry)),
        };
        Self {
            left,
            right,
            verdict: Verdict::OnlyIn(side),
        }
    }

    /// The item on `side`, if it's there.
    pub fn on(&self, side: Side) -> Option<&Entry> {
        match side {
            Side::Left => self.left.as_ref(),
            Side::Right => self.right.as_ref(),
        }
    }

    /// What the row is sorted by: the left item, or the right one where there's no left.
    fn shown(&self) -> Option<&Entry> {
        self.left.as_ref().or(self.right.as_ref())
    }
}

/// An item that's missing or older on the other side, and where a copy of it would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// The item to copy.
    pub from: PathBuf,
    /// The side it would be copied to.
    pub to: Side,
    /// The folder it would go into.
    pub into: PathBuf,
    /// Whether an older file of its name is there (so copying asks first).
    pub replaces: bool,
}

/// What [`look_inside`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inside {
    /// How the two folders compare: the same, different, or unsure.
    pub verdict: Verdict,
    /// What's missing or older on either side, at any depth.
    pub copies: Vec<Copy>,
}

/// Whether two folders can be compared: not the same one, and neither inside the other.
pub fn can_compare(left: &Path, right: &Path) -> bool {
    !paths::is_within(left, right) && !paths::is_within(right, left)
}

/// The folder opposite `to`, after going to it from `from` on one side of a comparison that started
/// at `root` there and at `other_root` on the other side, which is now at `other`. `in_both` says
/// whether a folder of that name is in both folders compared now. `None` if there's none to go to:
/// `to` is outside `root`, or not known to be on the other side.
pub fn opposite(
    (root, from, to): (&Path, &Path, &Path),
    (other_root, other): (&Path, &Path),
    in_both: impl Fn(&std::ffi::OsStr) -> bool,
) -> Option<PathBuf> {
    if !paths::is_within(to, root) {
        return None;
    }
    let wanted = paths::rebased(to, root, other_root);
    // Up again: the other side came that way. Down: one step, into a folder both have.
    let up = paths::is_within(other, &wanted);
    let down = to.parent().is_some_and(|parent| paths::same(parent, from))
        && to.file_name().is_some_and(in_both);
    (up || down).then_some(wanted)
}

/// Lines up the items of two folders by name. Every item is in exactly one pair. Letter case is
/// ignored as Windows does, but where a folder holds both "a" and "A" the exact name goes first.
pub fn pair(left: &[Entry], right: &[Entry]) -> Vec<Pair> {
    let mut by_name: HashMap<OsString, Vec<usize>> = HashMap::with_capacity(right.len());
    for (i, entry) in right.iter().enumerate() {
        by_name
            .entry(paths::part(&entry.real_name()))
            .or_default()
            .push(i);
    }
    let mut partner: Vec<Option<usize>> = vec![None; left.len()];
    for exact in [true, false] {
        for (entry, partner) in left.iter().zip(&mut partner) {
            if partner.is_some() {
                continue;
            }
            let name = entry.real_name();
            let Some(free) = by_name.get_mut(&paths::part(&name)) else {
                continue;
            };
            let found = free
                .iter()
                .position(|&i| !exact || right[i].real_name() == name);
            *partner = found.map(|at| free.remove(at));
        }
    }
    let mut taken = vec![false; right.len()];
    let mut pairs = Vec::with_capacity(left.len().max(right.len()));
    for (entry, partner) in left.iter().zip(partner) {
        pairs.push(match partner {
            Some(i) => {
                taken[i] = true;
                Pair::both(entry.clone(), right[i].clone())
            }
            None => Pair::only(Side::Left, entry.clone()),
        });
    }
    let alone = right.iter().zip(taken).filter(|(_, taken)| !taken);
    pairs.extend(alone.map(|(entry, _)| Pair::only(Side::Right, entry.clone())));
    pairs
}

/// Puts the rows in `order`, as a folder's list is.
pub fn sort(pairs: &mut [Pair], order: SortOrder) {
    pairs.sort_by(|a, b| match (a.shown(), b.shown()) {
        (Some(a), Some(b)) => sort::compare(a, b, order),
        _ => Ordering::Equal,
    });
}

/// What could be copied for `pair`, found in the folders `left` and `right`: the item missing or
/// older on the other side. Nothing for items that are the same, unsure, or different with neither
/// newer (which to keep is the user's to say), nor for folders on both sides: [`look_inside`]
/// gives what's in those.
pub fn copy_of(pair: &Pair, left: &Path, right: &Path) -> Option<Copy> {
    let (side, replaces) = match pair.verdict {
        Verdict::OnlyIn(side) => (side, false),
        Verdict::Newer(side) => (side, true),
        _ => return None,
    };
    let (here, there) = match side {
        Side::Left => (left, right),
        Side::Right => (right, left),
    };
    Some(Copy {
        from: pair.on(side)?.path_in(here),
        to: side.other(),
        into: there.to_path_buf(),
        replaces,
    })
}

/// Compares everything inside the folders `left` and `right`, hidden items included. `None` if
/// `stop` was set before it finished.
pub fn look_inside(left: &Path, right: &Path, fs: &dyn Fs, stop: &AtomicBool) -> Option<Inside> {
    let mut to_read = vec![(left.to_path_buf(), right.to_path_buf())];
    let mut copies = Vec::new();
    let (mut differs, mut unsure) = (false, false);
    while let Some((left, right)) = to_read.pop() {
        if stop.load(Atomic::Relaxed) {
            return None;
        }
        // A folder that can't be read isn't an empty one: nothing in it may count as missing.
        let (Ok(on_left), Ok(on_right)) = (fs.read_dir(&left), fs.read_dir(&right)) else {
            unsure = true;
            continue;
        };
        for pair in pair(&on_left, &on_right) {
            match pair.verdict {
                Verdict::Same => {}
                Verdict::Unsure => unsure = true,
                Verdict::Pending => {
                    if let (Some(l), Some(r)) = (&pair.left, &pair.right) {
                        to_read.push((l.path_in(&left), r.path_in(&right)));
                    }
                }
                Verdict::OnlyIn(_) | Verdict::Newer(_) | Verdict::Differs | Verdict::OtherKind => {
                    differs = true;
                    copies.extend(copy_of(&pair, &left, &right));
                }
            }
        }
    }
    let verdict = if differs {
        Verdict::Differs
    } else if unsure {
        Verdict::Unsure
    } else {
        Verdict::Same
    };
    Some(Inside { verdict, copies })
}

/// Compares two items of the same name by what their folders' lists say.
fn judge(left: &Entry, right: &Entry) -> Verdict {
    match (left.kind, right.kind) {
        (EntryKind::Link, _) | (_, EntryKind::Link) => Verdict::Unsure,
        (EntryKind::Dir, EntryKind::Dir) => Verdict::Pending,
        (EntryKind::File, EntryKind::File) => judge_files(left, right),
        (EntryKind::File, EntryKind::Dir) | (EntryKind::Dir, EntryKind::File) => Verdict::OtherKind,
    }
}

fn judge_files(left: &Entry, right: &Entry) -> Verdict {
    let newer = match (left.modified, right.modified) {
        (Some(l), Some(r)) => newer(l, r),
        _ if left.size == right.size => return Verdict::Unsure,
        _ => None,
    };
    match newer {
        Some(side) => Verdict::Newer(side),
        None if left.size == right.size => Verdict::Same,
        None => Verdict::Differs,
    }
}

/// The side with the later date, if they're really apart ([`is_later`]).
fn newer(left: SystemTime, right: SystemTime) -> Option<Side> {
    if is_later(left, right) {
        Some(Side::Left)
    } else if is_later(right, left) {
        Some(Side::Right)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
