//! Answering a search from the index (Phase 5 task 5c): the whole PC at once, or one folder and
//! everything below it, without reading a single folder on the disk.
//!
//! Each drive's [`LiveIndex`] (its list plus the changes since) is gone through item by item on
//! its own thread. The cheap tests come first: is the item still there and inside the folder
//! searched, do the show switches let it show. A name is tested against the words only once per
//! **distinct** name (the list keeps each name once, and many items share one: `desktop.ini`,
//! `index.js`), so most items cost a lookup. The filters and, only for `folder\name` words, the
//! item's folder path come last.
//!
//! The answer is a [`Snapshot`] like the subfolder walk's, so the list shows it the same way:
//! items matching as typed and similar ones, sorted, capped at [`MAX_FOUND`] / [`MAX_SIMILAR`]
//! (the items the user opens most are listed first, so they're looked for past the caps too).
//! A whole-PC result's [`Entry::within`] is the full path of its folder (`C:\Users\me`); one
//! below a folder gets its path below that folder, exactly as the walk gives it, so the two can
//! stand in for each other.
//!
//! A search inside files (`content:`, [`crate::search::inside`]) asks for the files to read
//! instead ([`whole_to_read`], [`below_to_read`]): the same items, only those that can hold text,
//! newest first, so what was worked on lately is read first.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

use super::{IN_ROOT, ItemFlags, ItemId, LiveIndex};
use crate::entry::Entry;
use crate::format::LocalTime;
use crate::search::inside::{self, MAX_TO_READ};
use crate::search::matcher::{Facts as ItemFacts, Found, ItemMatcher};
use crate::search::order::{self, OpenedMost, ResultOrder};
use crate::search::query::Query;
use crate::search::walk::{MAX_FOUND, MAX_SIMILAR, Snapshot};
use crate::sort::{SortKey, SortOrder};
use crate::visibility::Visibility;

/// How many items are gone through between looks at the stop flag.
const STOP_CHECK_EVERY: usize = 1 << 16;

/// What a search from the index needs to know besides the lists.
pub struct AnswerJob<'a> {
    /// What's looked for.
    pub query: &'a Query,
    /// Which items show (hidden items and protected system files follow the switches).
    pub visibility: Visibility,
    /// Now, in local time (for `dm:`).
    pub now: LocalTime,
    /// A moment in local time (only asked when the query has a date filter).
    pub local_time: &'a (dyn Fn(SystemTime) -> Option<LocalTime> + Sync),
    /// The order the results are listed in (asked once everything is found, so a new sort
    /// chosen meanwhile is followed).
    pub order: &'a (dyn Fn() -> ResultOrder + Sync),
    /// Run at the start of each drive's thread (the app puts it in background mode).
    pub prepare_thread: &'a (dyn Fn() + Sync),
}

/// Searches every list in `indexes` (one per drive). `None` if `stop` was set meanwhile.
pub fn whole(
    job: &AnswerJob<'_>,
    indexes: &[Arc<LiveIndex>],
    stop: &AtomicBool,
) -> Option<Snapshot> {
    let started = Instant::now();
    let all = search_all(job, indexes, stop)?;
    Some(all.into_snapshot(&(job.order)(), started))
}

/// The files to read for a search inside files.
#[derive(Debug)]
pub struct ToRead {
    /// Newest first, at most [`MAX_TO_READ`].
    pub files: Vec<Entry>,
    /// There were more.
    pub newest_only: bool,
}

/// The files on every drive that `job`'s `content:` words are looked for in. `None` if `stop` was
/// set meanwhile.
pub fn whole_to_read(
    job: &AnswerJob<'_>,
    indexes: &[Arc<LiveIndex>],
    stop: &AtomicBool,
) -> Option<ToRead> {
    search_all(job, indexes, stop).map(Part::into_files)
}

/// The same for `folder` and everything below it. `None` also when the list can't answer for it
/// (see [`below`]) or holds more files than are kept here (the walk reads them all).
pub fn below_to_read(
    job: &AnswerJob<'_>,
    live: &LiveIndex,
    folder: &Path,
    stop: &AtomicBool,
) -> Option<ToRead> {
    let scope = scope_of(live, folder, &job.visibility)?;
    let files = search_one(job, live, &scope, stop)?.into_files();
    (!files.newest_only).then_some(files)
}

/// Every drive's part, put together. `None` if stopped.
fn search_all(job: &AnswerJob<'_>, indexes: &[Arc<LiveIndex>], stop: &AtomicBool) -> Option<Part> {
    let parts: Vec<Option<Part>> = std::thread::scope(|scope| {
        let threads: Vec<_> = indexes
            .iter()
            .map(|live| {
                scope.spawn(move || {
                    (job.prepare_thread)();
                    search_one(job, live, &Scope::Everything, stop)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|t| {
                t.join().unwrap_or_else(|_| {
                    log::error!("searching a drive's index panicked");
                    Some(Part::default())
                })
            })
            .collect()
    });
    let mut all = Part::default();
    for part in parts {
        let part = part?;
        all.as_typed.extend(part.as_typed);
        all.similar.extend(part.similar);
        all.folders += part.folders;
        all.capped |= part.capped;
    }
    Some(all)
}

/// Searches the folder `folder` and everything below it in `live` (the list of the drive it's
/// on). `None` when the list can't answer for it (it doesn't hold the folder, the folder is a
/// link, or it's inside a hidden folder the switches hide: the walk does those), or `stop` was
/// set meanwhile.
pub fn below(
    job: &AnswerJob<'_>,
    live: &LiveIndex,
    folder: &Path,
    stop: &AtomicBool,
) -> Option<Snapshot> {
    let started = Instant::now();
    let scope = scope_of(live, folder, &job.visibility)?;
    let part = search_one(job, live, &scope, stop)?;
    Some(part.into_snapshot(&(job.order)(), started))
}

/// Which items a search takes.
enum Scope {
    /// The whole drive; results carry their folder's full path.
    Everything,
    /// The items below one folder; results carry their path below it.
    Below {
        /// The folder's item, `None` for the drive's root.
        top: Option<ItemId>,
        /// Its path below the root, lowercase, with a `\` after it ("" for the root).
        key_prefix: String,
        /// How many names its path below the root has (0 for the root).
        depth: usize,
    },
}

/// The scope for searching `folder` in `live`, if the list can answer for it.
fn scope_of(live: &LiveIndex, folder: &Path, visibility: &Visibility) -> Option<Scope> {
    let below = folder.strip_prefix(live.root()).ok().or_else(|| {
        // The same drive written in another case ("c:\" for "C:\").
        let root = live.root().to_str()?;
        let text = folder.to_str()?;
        (text.len() >= root.len() && text[..root.len()].eq_ignore_ascii_case(root))
            .then(|| Path::new(&text[root.len()..]))
    })?;
    let parts: Vec<&str> = below
        .components()
        .map(|c| match c {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if parts.is_empty() {
        return Some(Scope::Below {
            top: None,
            key_prefix: String::new(),
            depth: 0,
        });
    }
    let joined = parts.join("\\");
    let top = live.find_listed(&joined)?;
    let facts = live.facts(top);
    // Links aren't read, so there's nothing below them in the list.
    if !facts.is_dir() || super::build::is_not_read_below(&joined) {
        return None;
    }
    // Everything inside a hidden folder is flagged as being under one; the walk shows the
    // folder's own items all the same, so it searches inside folders the switches hide.
    if !facts.flags.for_contents().shows(visibility) {
        return None;
    }
    Some(Scope::Below {
        top: Some(top),
        key_prefix: format!("{}\\", joined.to_lowercase()),
        depth: parts.len(),
    })
}

/// What one drive gave.
#[derive(Default)]
struct Part {
    as_typed: Vec<Entry>,
    similar: Vec<Entry>,
    /// Folders inside the scope.
    folders: u64,
    capped: bool,
}

impl Part {
    fn into_snapshot(mut self, order: &ResultOrder, started: Instant) -> Snapshot {
        order.sort(&mut self.as_typed);
        order.sort(&mut self.similar);
        if self.as_typed.len() > MAX_FOUND {
            self.as_typed.truncate(MAX_FOUND);
            self.capped = true;
        }
        self.similar.truncate(MAX_SIMILAR);
        Snapshot {
            as_typed: self.as_typed.into(),
            similar: self.similar.into(),
            folders: self.folders,
            unreadable: 0,
            elapsed: started.elapsed(),
            done: true,
            capped: self.capped,
            error: None,
            inside: None,
        }
    }

    /// The files found by a search inside files, newest first.
    fn into_files(mut self) -> ToRead {
        self.keep_newest();
        ToRead {
            files: self.as_typed,
            newest_only: self.capped,
        }
    }

    /// Puts the files found newest first and drops those past [`MAX_TO_READ`].
    fn keep_newest(&mut self) {
        order::sort(&mut self.as_typed, SortOrder::new(SortKey::Modified, true));
        if self.as_typed.len() > MAX_TO_READ {
            self.as_typed.truncate(MAX_TO_READ);
            self.capped = true;
        }
    }

    /// Keeps `entry` if there's room, or if it's one of those `first` in the list.
    fn take(&mut self, entry: Entry, found: Found, first: Option<&OpenedMost>) {
        if !self.has_room(found) && first.is_none_or(|first| first.weight(&entry).is_none()) {
            return;
        }
        match found {
            Found::AsTyped => self.as_typed.push(entry),
            Found::Similar => self.similar.push(entry),
        }
    }

    /// Whether an item called `name` that matched as `found` may still be kept (asked before the
    /// costlier tests).
    fn may_take(&self, found: Found, name: &str, first: Option<&OpenedMost>) -> bool {
        self.has_room(found) || first.is_some_and(|first| first.knows_name(name))
    }

    fn has_room(&self, found: Found) -> bool {
        match found {
            Found::AsTyped => !self.full(),
            Found::Similar => self.similar.len() < MAX_SIMILAR,
        }
    }

    fn full(&self) -> bool {
        self.as_typed.len() >= MAX_FOUND
    }
}

/// A name's test result, kept per distinct name.
const UNKNOWN: u8 = 0;
const NO_MATCH: u8 = 1;
const AS_TYPED: u8 = 2;
const SIMILAR: u8 = 3;

/// Searches one drive's list within `scope`. `None` if stopped.
fn search_one(
    job: &AnswerJob<'_>,
    live: &LiveIndex,
    scope: &Scope,
    stop: &AtomicBool,
) -> Option<Part> {
    let list = &**live.list();
    let mut matcher = ItemMatcher::new(job.query, job.now);
    // Files to read for `content:` words: all of them are gone through for the newest.
    let to_read = !job.query.content().is_empty();
    let similar_too = job.query.can_be_similar() && !to_read;
    let wants_dates = matcher.needs_dates();
    let wants_folder = matcher.needs_folder();
    let mut part = Part::default();
    // Looked for even once the list is full.
    let first = (job.order)().first.filter(|_| !to_read);
    let first = first.as_deref();
    // Each item's "left out": gone, or outside the folder searched. Folders come before what's
    // inside them, so one pass in order settles every item from its folder.
    let top = match scope {
        Scope::Below { top, .. } => Some(*top),
        Scope::Everything => None,
    };
    let left_out: Option<Vec<bool>> =
        (live.any_gone() || matches!(top, Some(Some(_)))).then(|| {
            let mut out = vec![false; list.len()];
            for (at, &folder) in list.parents.iter().enumerate() {
                let id = at as ItemId;
                out[at] = if folder == IN_ROOT {
                    // Directly in the root: outside any folder searched.
                    matches!(top, Some(Some(_))) || live.removed_itself(id)
                } else if top == Some(Some(folder)) {
                    live.removed_itself(id)
                } else {
                    out.get(folder as usize).copied().unwrap_or(true) || live.removed_itself(id)
                };
            }
            out
        });
    let mut names = vec![UNKNOWN; list.names().len()];
    let mut folder_text = String::new();
    for at in 0..list.len() {
        if at % STOP_CHECK_EVERY == 0 && stop.load(Ordering::Relaxed) {
            return None;
        }
        if left_out.as_ref().is_some_and(|out| out[at]) {
            continue;
        }
        let id = at as ItemId;
        let facts = live.facts(id);
        if !facts.flags.shows(&job.visibility) {
            continue;
        }
        if facts.is_dir() {
            part.folders += 1;
        }
        let Some(name_id) = list.name_id(id) else {
            continue;
        };
        let slot = &mut names[name_id as usize];
        if *slot == UNKNOWN {
            *slot = match matcher.name_found(list.names().get(name_id), similar_too) {
                Some(Found::AsTyped) => AS_TYPED,
                Some(Found::Similar) => SIMILAR,
                None => NO_MATCH,
            };
        }
        let found = match *slot {
            AS_TYPED => Found::AsTyped,
            SIMILAR => Found::Similar,
            _ => continue,
        };
        let name = list.name(id);
        if !to_read && !part.may_take(found, name, first) {
            continue;
        }
        if wants_folder {
            folder_text = list.folder_of(id).to_string_lossy().into_owned();
        }
        if !passes(&mut matcher, job, name, &folder_text, facts, wants_dates) {
            continue;
        }
        let mut entry = facts.entry(name);
        if to_read && !inside::run::is_readable(&entry) {
            continue;
        }
        entry.within = match scope {
            Scope::Everything => Some(list.folder_of(id).into()),
            Scope::Below { top, .. } => relative_folder(list, id, *top).map(Into::into),
        };
        if to_read {
            part.as_typed.push(entry);
            if part.as_typed.len() >= MAX_TO_READ * 2 {
                part.keep_newest();
            }
            continue;
        }
        part.take(entry, found, first);
        if part.full() {
            part.capped = true;
            if first.is_none() {
                return Some(part);
            }
        }
    }
    // Items added since the list was read.
    let (key_prefix, depth) = match scope {
        Scope::Everything => ("", 0),
        Scope::Below {
            key_prefix, depth, ..
        } => (key_prefix.as_str(), *depth),
    };
    for (key, item) in live.added_by_key() {
        if !key.starts_with(key_prefix) {
            continue;
        }
        let facts = item.facts();
        if !facts.flags.shows(&job.visibility) {
            continue;
        }
        if facts.is_dir() {
            part.folders += 1;
        }
        let Some(found) = matcher.name_found(item.name(), similar_too) else {
            continue;
        };
        if !to_read && !part.may_take(found, item.name(), first) {
            continue;
        }
        let path = item.path_in(live.root());
        let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
        if wants_folder {
            folder_text = folder.to_string_lossy().into_owned();
        }
        if !passes(
            &mut matcher,
            job,
            item.name(),
            &folder_text,
            facts,
            wants_dates,
        ) {
            continue;
        }
        let mut entry = item.entry();
        if to_read && !inside::run::is_readable(&entry) {
            continue;
        }
        entry.within = match scope {
            Scope::Everything => Some(folder.into()),
            Scope::Below { .. } => {
                // Its folder's names below the folder searched.
                let inside: Vec<&str> = item.below().split('\\').collect();
                let between = &inside[depth.min(inside.len())..inside.len().saturating_sub(1)];
                (!between.is_empty()).then(|| PathBuf::from(between.join("\\")).into())
            }
        };
        if to_read {
            part.as_typed.push(entry);
            continue;
        }
        part.take(entry, found, first);
        if part.full() {
            part.capped = true;
            if first.is_none() {
                break;
            }
        }
    }
    // The folder searched counts as read, as in the walk.
    if matches!(scope, Scope::Below { .. }) {
        part.folders += 1;
    }
    Some(part)
}

/// The filters (and `folder\name` words) for an item called `name` in the folder `folder`.
fn passes(
    matcher: &mut ItemMatcher<'_>,
    job: &AnswerJob<'_>,
    name: &str,
    folder: &str,
    facts: super::Facts,
    wants_dates: bool,
) -> bool {
    let is_dir = facts.is_dir() || facts.flags.contains(ItemFlags::LINK_TO_DIR);
    let is_file = !facts.flags.contains(ItemFlags::DIR) && !facts.flags.contains(ItemFlags::LINK);
    let modified = if wants_dates {
        facts
            .entry(name)
            .modified
            .and_then(|at| (job.local_time)(at))
    } else {
        None
    };
    let item = ItemFacts {
        name,
        folder,
        is_dir,
        size: is_file.then_some(facts.size),
        modified,
    };
    matcher.passes_filters(&item) && matcher.folder_matches(folder)
}

/// The path of item `id`'s folder below the folder `top` (`None` for the root): `None` when the
/// item is directly in it.
fn relative_folder(list: &super::NameIndex, id: ItemId, top: Option<ItemId>) -> Option<PathBuf> {
    let mut chain = Vec::new();
    let mut at = list.parent(id);
    while let Some(folder) = at {
        if Some(folder) == top || chain.len() > list.len() {
            break;
        }
        chain.push(list.name(folder));
        at = list.parent(folder);
    }
    if chain.is_empty() {
        return None;
    }
    chain.reverse();
    Some(chain.iter().collect())
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
