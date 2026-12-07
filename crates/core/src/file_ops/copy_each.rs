//! Copying each item into a folder of its own choosing ([`super::Request::CopyEach`]), as one
//! operation with one undo: what comparing two folders copies across, at any depth.
//!
//! Each folder's items are planned as any copy into it is, so a name already taken is a clash to ask
//! about (rule S2). A folder that can't be read (or has gone since) only holds up its own items, and
//! is never made.
//!
//! Reads the disk: runs on the worker thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::plan::{Blocked, Step, transfer};
use super::{Action, paths};
use crate::fs::Fs;

/// One step per item (with the folder it goes into), those for the same folder together.
pub(super) fn copy_each(items: &[(PathBuf, PathBuf)], fs: &dyn Fs) -> Vec<Step> {
    let mut groups: Vec<(&Path, Vec<PathBuf>)> = Vec::new();
    let mut group_of = HashMap::new();
    for (item, into) in items {
        let at = *group_of.entry(paths::key(into)).or_insert_with(|| {
            groups.push((into, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(item.clone());
    }
    groups
        .into_iter()
        .flat_map(|(into, sources)| {
            transfer(&sources, into, false, fs).unwrap_or_else(|why| {
                sources
                    .into_iter()
                    .map(|from| {
                        let to = from.file_name().map_or(into.into(), |name| into.join(name));
                        Step::blocked(Action::Copy { from, to }, Blocked::NoPlace(why.clone()))
                    })
                    .collect()
            })
        })
        .collect()
}
