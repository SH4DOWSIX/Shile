//! What copying across takes, while comparing ([`missing_and_newer`], [`chosen`]): each item with the
//! folder it goes into, ready for [`Request::CopyEach`](crate::file_ops::Request::CopyEach).
//!
//! Only ever from the lines shown, so a filter limits it. Folders both sides have are never copied
//! whole: only what's missing or older inside them is. While a folder concerned hasn't been looked
//! into, there's no answer rather than a part of one.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;

use super::lines::{Insides, folder_key};
use super::{Pair, Side, Verdict, copy_of};
use crate::entry::EntryKind;

/// An item, and the folder it goes into.
pub type Going = (PathBuf, PathBuf);

/// Everything in `pairs` that's missing or older on the side opposite `from`, at any depth. `folders`
/// are the two compared (left, right). `None` while some folders haven't been looked into.
pub fn missing_and_newer(
    pairs: &[Pair],
    from: Side,
    folders: &[PathBuf; 2],
    insides: &Insides,
) -> Option<Vec<Going>> {
    gather(pairs, |pair| suggested(pair, from, folders, insides))
}

/// What copying the items called `names` (exactly) on `from` takes: each that isn't the same on the
/// other side, even where that one is newer (the user picked it, and is asked before anything is
/// replaced). Of a folder both have, what's missing or older inside.
pub fn chosen(
    pairs: &[Pair],
    names: &HashSet<OsString>,
    from: Side,
    folders: &[PathBuf; 2],
    insides: &Insides,
) -> Option<Vec<Going>> {
    let picked = pairs.iter().filter(|pair| {
        pair.on(from)
            .is_some_and(|entry| names.contains(&*entry.real_name()))
    });
    gather(picked, |pair| {
        let [left, right] = folders;
        let (here, there) = match from {
            Side::Left => (left, right),
            Side::Right => (right, left),
        };
        match (pair.verdict, pair.on(from)) {
            (Verdict::Same, _) | (_, None) => Some(Vec::new()),
            (_, Some(_)) if both_folders(pair) => suggested(pair, from, folders, insides),
            (_, Some(entry)) => Some(vec![(entry.path_in(here), there.clone())]),
        }
    })
}

fn gather<'p>(
    pairs: impl IntoIterator<Item = &'p Pair>,
    of: impl Fn(&Pair) -> Option<Vec<Going>>,
) -> Option<Vec<Going>> {
    let each: Option<Vec<Vec<Going>>> = pairs.into_iter().map(of).collect();
    each.map(|each| each.into_iter().flatten().collect())
}

fn both_folders(pair: &Pair) -> bool {
    Side::BOTH.into_iter().all(|side| {
        pair.on(side)
            .is_some_and(|entry| entry.kind == EntryKind::Dir)
    })
}

/// What's missing or older opposite `from`, of one pair.
fn suggested(
    pair: &Pair,
    from: Side,
    folders: &[PathBuf; 2],
    insides: &Insides,
) -> Option<Vec<Going>> {
    let copies = match pair.verdict {
        Verdict::Pending => return None,
        _ if both_folders(pair) => {
            let (_, inside) = insides.get(&folder_key(pair)?)?;
            inside.copies.clone()
        }
        _ => copy_of(pair, &folders[0], &folders[1])
            .into_iter()
            .collect(),
    };
    let this_way = copies.into_iter().filter(|copy| copy.to == from.other());
    Some(this_way.map(|copy| (copy.from, copy.into)).collect())
}

#[cfg(test)]
#[path = "across_tests.rs"]
mod tests;
