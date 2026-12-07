//! Planning: what the user asked for ([`Request`]) becomes a [`Plan`], one [`Step`] per item,
//! before anything is touched.
//!
//! Planning only reads. It finds items that can't be done ([`Blocked`]: gone, a folder into
//! itself, a name Windows won't take…) and every target name that's already taken, so the user
//! can choose for each ([`Choice`]); until they do, a clash is skipped, never replaced (rule S2).
//! Runs on a worker thread: it may list the destination folder.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::Action;
use super::marks::{self, Mark};
use super::names::{self, BadName};
use super::paths;
use crate::entry::{Entry, EntryKind};
use crate::fs::{Fs, FsError};
use crate::recycle_bin::Recycled;

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Copy these items into the folder `dest`.
    Copy {
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    /// Copy each of these items into the folder given with it, as one operation
    /// ([`super::copy_each`]).
    CopyEach { items: Vec<(PathBuf, PathBuf)> },
    /// Move these items into the folder `dest`.
    Move {
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    /// Give `item` a new name in the same folder.
    Rename { item: PathBuf, name: String },
    /// Give each of these items its new name, as one operation ([`super::rename_many`]).
    RenameMany { items: Vec<(PathBuf, String)> },
    /// Create an empty folder called `name` in `parent`.
    NewFolder { parent: PathBuf, name: String },
    /// Create an empty file called `name` in `parent`.
    NewFile { parent: PathBuf, name: String },
    /// Send these items to the Recycle Bin.
    Recycle { items: Vec<PathBuf> },
    /// Delete these items for good (after the user confirmed, rule S1).
    Delete { items: Vec<PathBuf> },
    /// Make a shortcut to each of these items in the folder `dest` ("report.pdf - Shortcut").
    Shortcuts { items: Vec<PathBuf>, dest: PathBuf },
    /// Make a folder called `name` in `parent` and move these items into it, as one operation
    /// (one undo). The items move only if the folder is made.
    MoveToNewFolder {
        sources: Vec<PathBuf>,
        parent: PathBuf,
        name: String,
    },
    /// Bring these items back from the Recycle Bin to where they were deleted from, making any
    /// folder that's gone since ([`super::restore`]).
    Restore { items: Vec<Recycled> },
    /// Delete these items in the Recycle Bin for good (emptying it is this with every item), only
    /// ever after the user confirmed it (rule S1; [`super::purge`]).
    Purge { items: Vec<Recycled> },
    /// Turn `mark` on (or off) for these items ([`super::marks`]).
    SetMark {
        items: Vec<PathBuf>,
        mark: Mark,
        on: bool,
    },
    /// Unblock these downloaded files ([`super::marks`]).
    Unblock { items: Vec<PathBuf> },
    /// Bring what was unpacked from an archive into the folder `dest` ([`super::unpacked`]).
    Extract {
        /// The archive it came from.
        archive: PathBuf,
        /// Shile's temporary folder, holding the unpacked items.
        staged: PathBuf,
        /// The items in it, by name.
        names: Vec<OsString>,
        dest: PathBuf,
        /// What arrives is a folder made for it: it takes a free name rather than asking.
        new_folder: bool,
    },
    /// Bring a newly made archive into the folder `dest` ([`super::unpacked`]).
    Compress {
        /// What went into it.
        items: Vec<PathBuf>,
        /// Shile's temporary folder, holding the archive.
        staged: PathBuf,
        /// The archive's name.
        name: String,
        dest: PathBuf,
    },
}

impl Request {
    /// What sort of operation it is.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Copy { .. } | Self::CopyEach { .. } => Kind::Copy,
            Self::Move { .. } | Self::MoveToNewFolder { .. } => Kind::Move,
            Self::Rename { .. } | Self::RenameMany { .. } => Kind::Rename,
            Self::NewFolder { .. } => Kind::NewFolder,
            Self::NewFile { .. } => Kind::NewFile,
            Self::Recycle { .. } => Kind::Recycle,
            Self::Delete { .. } | Self::Purge { .. } => Kind::Delete,
            Self::Shortcuts { .. } => Kind::Shortcut,
            Self::Restore { .. } => Kind::Restore,
            Self::SetMark { .. } => Kind::Mark,
            Self::Unblock { .. } => Kind::Unblock,
            Self::Extract { .. } => Kind::Extract,
            Self::Compress { .. } => Kind::Compress,
        }
    }
}

/// What sort of operation a plan or record is, for its wording ("Undo rename").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Copy,
    Move,
    Rename,
    NewFolder,
    NewFile,
    Recycle,
    Delete,
    /// Making shortcuts.
    Shortcut,
    /// Bringing items back from the Recycle Bin.
    Restore,
    /// Turning a mark (Read-only, Hidden) on or off.
    Mark,
    /// Unblocking downloaded files.
    Unblock,
    /// Extracting from an archive.
    Extract,
    /// Making an archive.
    Compress,
    /// Reversing an earlier operation.
    Undo,
}

impl Kind {
    /// Whether its items are made by Shile in a temporary folder of its own, then brought in as new
    /// ones ([`super::unpacked`]).
    pub fn brings_in(self) -> bool {
        matches!(self, Self::Extract | Self::Compress)
    }
}

/// Why a step can't be done at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The item isn't there any more.
    Missing,
    /// The item couldn't be read.
    Unreadable(FsError),
    /// The folder it was to go into couldn't be read, or has gone.
    NoPlace(FsError),
    /// A folder can't go into itself or into one of its own folders.
    IntoItself,
    /// Moving an item into the folder it's already in does nothing.
    AlreadyThere,
    /// Windows won't accept the new name.
    BadName(BadName),
    /// A rename or new item whose name is already in use (these are never replaced).
    NameTaken,
    /// The new folder it was to go into wasn't made, so it stayed where it was.
    NoFolder,
    /// It's inside a folder that's being renamed in the same go.
    FolderRenamed,
    /// It's already that way: the mark already on (or off), the file not blocked, or (undoing
    /// an unblock) a download note there again, which is left as it is.
    AlreadySo,
}

/// The user's answer when a target name is already taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    /// Leave this item out.
    Skip,
    /// Keep both: the new item gets a free name ("report (2).pdf").
    KeepBoth,
    /// Replace what's there; the old item goes to the Recycle Bin.
    Replace,
    /// Two folders: what's inside the one coming in goes into the one already there, and any
    /// name clashing inside is asked about in turn ([`super::merge`]). Only for a folder meeting
    /// a folder ([`Step::can_merge`]); otherwise it counts as unanswered.
    Merge,
}

/// One item of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// What will be done.
    pub action: Action,
    /// The item being copied, moved, renamed or deleted, as it was when planned.
    pub incoming: Option<Entry>,
    /// Why it can't be done, if it can't.
    pub blocked: Option<Blocked>,
    /// What's already at the target, when its name is taken (a clash to ask about).
    pub existing: Option<Entry>,
    /// The user's answer to a clash. `None` until asked; an unanswered clash is skipped.
    pub choice: Option<Choice>,
}

impl Step {
    /// A step with nothing in its way.
    pub fn ready(action: Action, incoming: Option<Entry>) -> Self {
        Self {
            action,
            incoming,
            blocked: None,
            existing: None,
            choice: None,
        }
    }

    pub(super) fn blocked(action: Action, why: Blocked) -> Self {
        Self {
            blocked: Some(why),
            ..Self::ready(action, None)
        }
    }

    /// Whether the item is a folder (or a link to one), for "keep both" names.
    pub fn is_folder(&self) -> bool {
        self.incoming
            .as_ref()
            .is_some_and(|e| e.kind != EntryKind::File)
    }

    /// Whether this is a folder meeting a folder of the same name, which can be merged. Links
    /// are never merged: their insides belong somewhere else.
    pub fn can_merge(&self) -> bool {
        let is_dir = |e: &Option<Entry>| e.as_ref().is_some_and(|e| e.kind == EntryKind::Dir);
        self.blocked.is_none()
            && matches!(self.action, Action::Copy { .. } | Action::Move { .. })
            && is_dir(&self.incoming)
            && is_dir(&self.existing)
    }

    /// Whether this step is a clash still waiting for the user's answer.
    pub fn needs_choice(&self) -> bool {
        self.blocked.is_none() && self.existing.is_some() && self.choice.is_none()
    }

    /// Whether the runner will try this step: not blocked, not left out by the user, and not a
    /// clash nobody answered (which is left alone).
    pub fn will_run(&self) -> bool {
        self.blocked.is_none() && self.choice != Some(Choice::Skip) && !self.needs_choice()
    }
}

/// Everything an operation will do, item by item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// What sort of operation this is.
    pub kind: Kind,
    /// One step per item, in the order asked.
    pub steps: Vec<Step>,
    /// Folders a merging move empties: each goes to the Recycle Bin once the steps are done, if
    /// it's empty by then (outermost first; run in reverse, so inner ones go first).
    pub tidy: Vec<PathBuf>,
}

impl Plan {
    /// A plan of these steps, with no folders to tidy away.
    pub fn new(kind: Kind, steps: Vec<Step>) -> Self {
        Self {
            kind,
            steps,
            tidy: Vec::new(),
        }
    }

    /// The clashes still waiting for an answer, by step index.
    pub fn clashes(&self) -> impl Iterator<Item = (usize, &Step)> {
        self.steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.needs_choice())
    }

    /// Answers the clash at step `index`.
    pub fn choose(&mut self, index: usize, choice: Choice) {
        if let Some(step) = self.steps.get_mut(index) {
            step.choice = Some(choice);
        }
    }

    /// Gives every clash not answered yet the same answer ("do this for the rest").
    pub fn choose_rest(&mut self, choice: Choice) {
        for step in self.steps.iter_mut().filter(|s| s.needs_choice()) {
            step.choice = Some(choice);
        }
    }

    /// Whether `step` is one of the items asked about (what "3 items" counts): every step but
    /// the folder "Move to new folder" makes for its items, and the folders a restore makes
    /// again for its items.
    pub fn is_item(&self, step: &Step) -> bool {
        !(matches!(self.kind, Kind::Move | Kind::Restore)
            && matches!(step.action, Action::NewFolder { .. }))
    }

    /// Each item step with its outcome from `outcomes` (one per step), the new folder of "Move
    /// to new folder" left out.
    pub fn items_with<'a, O>(
        &'a self,
        outcomes: &'a [O],
    ) -> impl Iterator<Item = (&'a Step, &'a O)> + 'a {
        self.steps
            .iter()
            .zip(outcomes)
            .filter(|(step, _)| self.is_item(step))
    }

    /// Whether any step has something to do.
    pub fn has_work(&self) -> bool {
        self.steps.iter().any(|s| s.blocked.is_none()) || !self.tidy.is_empty()
    }

    /// Whether any step is answered "merge" and still has to be opened up ([`super::merge`]).
    pub fn has_merges(&self) -> bool {
        self.steps.iter().any(|s| s.choice == Some(Choice::Merge))
    }
}

/// Plans `request`. Fails as a whole only when the destination folder can't be read.
pub fn plan(request: &Request, fs: &dyn Fs) -> Result<Plan, FsError> {
    Ok(match request {
        Request::Copy { sources, dest } => {
            Plan::new(Kind::Copy, transfer(sources, dest, false, fs)?)
        }
        Request::CopyEach { items } => {
            Plan::new(Kind::Copy, super::copy_each::copy_each(items, fs))
        }
        Request::Move { sources, dest } => {
            Plan::new(Kind::Move, transfer(sources, dest, true, fs)?)
        }
        Request::Rename { item, name } => {
            Plan::new(Kind::Rename, rename(item, name, fs).into_iter().collect())
        }
        Request::RenameMany { items } => {
            Plan::new(Kind::Rename, super::rename_many::rename_many(items, fs))
        }
        Request::NewFolder { parent, name } => {
            Plan::new(Kind::NewFolder, vec![new_item(parent, name, true, fs)])
        }
        Request::NewFile { parent, name } => {
            Plan::new(Kind::NewFile, vec![new_item(parent, name, false, fs)])
        }
        Request::Recycle { items } => Plan::new(Kind::Recycle, removal(items, false, fs)),
        Request::Delete { items } => Plan::new(Kind::Delete, removal(items, true, fs)),
        Request::Shortcuts { items, dest } => {
            Plan::new(Kind::Shortcut, shortcuts(items, dest, fs)?)
        }
        Request::MoveToNewFolder {
            sources,
            parent,
            name,
        } => Plan::new(Kind::Move, into_new_folder(sources, parent, name, fs)),
        Request::Restore { items } => Plan::new(Kind::Restore, super::restore::restore(items, fs)),
        Request::Purge { items } => Plan::new(Kind::Delete, super::purge::purge(items)),
        Request::SetMark { items, mark, on } => {
            Plan::new(Kind::Mark, marks::set_mark(items, *mark, *on, fs))
        }
        Request::Unblock { items } => Plan::new(Kind::Unblock, marks::unblock(items, fs)),
        Request::Extract {
            staged,
            names,
            dest,
            new_folder,
            ..
        } => Plan::new(
            Kind::Extract,
            super::unpacked::bring_in(staged, names, dest, *new_folder, fs)?,
        ),
        Request::Compress {
            staged, name, dest, ..
        } => Plan::new(
            Kind::Compress,
            super::unpacked::bring_in(staged, &[name.into()], dest, false, fs)?,
        ),
    })
}

/// The first free name in `dir` among `base`, "base (2)", "base (3)"… (what a new folder is
/// called before the user types a name).
pub fn free_name(dir: &Path, base: &str, is_folder: bool, fs: &dyn Fs) -> Option<String> {
    unused_name(base, is_folder, |n| exists(fs, &dir.join(n)))
}

/// The same, among names already known to be taken (a folder's listed items, and any item still
/// being made there): no disk reads, so the UI thread can offer a name straight away. Letter case
/// is ignored, as Windows does. Planning checks the disk again, so a name taken since is still
/// refused, never replaced.
pub fn free_name_among(
    taken: impl IntoIterator<Item = impl AsRef<OsStr>>,
    base: &str,
    is_folder: bool,
) -> Option<String> {
    let taken: HashSet<OsString> = taken.into_iter().map(|n| paths::part(n.as_ref())).collect();
    unused_name(base, is_folder, |n| taken.contains(&paths::part(n)))
}

/// `base` if `taken` says it's free, else the first free "base (2)", "base (3)"…
fn unused_name(
    base: &str,
    is_folder: bool,
    mut taken: impl FnMut(&OsStr) -> bool,
) -> Option<String> {
    let base = OsStr::new(base);
    let first = (!taken(base)).then(|| base.to_os_string());
    first
        .or_else(|| names::free_numbered(base, is_folder, taken))
        .and_then(|n| n.into_string().ok())
}

/// Whether anything is at `path`. Anything but a clear "not found" counts as there: if Shile
/// can't tell, it never assumes a name is free (rule S2).
pub(super) fn exists(fs: &dyn Fs, path: &Path) -> bool {
    !matches!(fs.metadata(path), Err(FsError::NotFound))
}

/// What a source item is, or why it can't be used.
pub(super) fn look(fs: &dyn Fs, path: &Path) -> Result<Entry, Blocked> {
    fs.metadata(path).map_err(|e| match e {
        FsError::NotFound => Blocked::Missing,
        e => Blocked::Unreadable(e),
    })
}

pub(super) fn transfer(
    sources: &[PathBuf],
    dest: &Path,
    moving: bool,
    fs: &dyn Fs,
) -> Result<Vec<Step>, FsError> {
    let in_dest: std::collections::HashMap<OsString, Entry> = fs
        .read_dir(dest)?
        .into_iter()
        .map(|e| (paths::part(&e.real_name()), e))
        .collect();
    // Names this plan will create in `dest`, so two items can't be given the same one.
    let mut claimed: HashSet<OsString> = HashSet::new();
    let make = |from: &Path, to: PathBuf| {
        let from = from.to_path_buf();
        if moving {
            Action::Move { from, to }
        } else {
            Action::Copy { from, to }
        }
    };
    let mut steps = Vec::with_capacity(sources.len());
    for source in sources {
        let Some(name) = source.file_name() else {
            steps.push(Step::blocked(
                make(source, dest.to_path_buf()),
                Blocked::Missing,
            ));
            continue;
        };
        let action = make(source, dest.join(name));
        let incoming = match look(fs, source) {
            Ok(entry) => entry,
            Err(why) => {
                steps.push(Step::blocked(action, why));
                continue;
            }
        };
        if incoming.is_dir() && paths::is_within(dest, source) {
            steps.push(Step::blocked(action, Blocked::IntoItself));
            continue;
        }
        let same_folder = source.parent().is_some_and(|p| paths::same(p, dest));
        if same_folder && moving {
            steps.push(Step::blocked(action, Blocked::AlreadyThere));
            continue;
        }
        let is_folder = incoming.kind != EntryKind::File;
        let free = |n: &OsStr| {
            !in_dest.contains_key(&paths::part(n)) && !claimed.contains(&paths::part(n))
        };
        let mut step = Step::ready(action, Some(incoming));
        if same_folder {
            // A copy into its own folder is "name - Copy", as in Explorer: never a clash.
            let copy = names::first_free(|n| names::copy_name(name, is_folder, n), |n| !free(n));
            match copy {
                Some(copy) => step.action = step.action.retarget(dest.join(copy)),
                None => step.blocked = Some(Blocked::NameTaken),
            }
        } else if claimed.contains(&paths::part(name)) {
            // Two items with the same name from different folders: the later one keeps both.
            match names::free_numbered(name, is_folder, |n| !free(n)) {
                Some(other) => step.action = step.action.retarget(dest.join(other)),
                None => step.blocked = Some(Blocked::NameTaken),
            }
        } else if let Some(existing) = in_dest.get(&paths::part(name)) {
            step.existing = Some(existing.clone());
        }
        if let Some(target) = step.action.target().and_then(Path::file_name) {
            claimed.insert(paths::part(target));
        }
        steps.push(step);
    }
    Ok(steps)
}

/// A rename's step, or none when the name doesn't change at all.
fn rename(item: &Path, name: &str, fs: &dyn Fs) -> Option<Step> {
    let parent = item.parent().unwrap_or(item);
    let to = parent.join(name);
    let action = Action::Rename {
        from: item.to_path_buf(),
        to: to.clone(),
    };
    if item.file_name() == Some(OsStr::new(name)) {
        return None;
    }
    if let Err(bad) = names::check(name) {
        return Some(Step::blocked(action, Blocked::BadName(bad)));
    }
    let incoming = match look(fs, item) {
        Ok(entry) => entry,
        Err(why) => return Some(Step::blocked(action, why)),
    };
    // Only the letter case changing ("report" → "Report") is the same name to Windows: fine.
    let case_only = item
        .file_name()
        .is_some_and(|old| paths::same_name(old, OsStr::new(name)));
    let mut step = Step::ready(action, Some(incoming));
    if !case_only && exists(fs, &to) {
        step.blocked = Some(Blocked::NameTaken);
        step.existing = fs.metadata(&to).ok();
    }
    Some(step)
}

fn new_item(parent: &Path, name: &str, folder: bool, fs: &dyn Fs) -> Step {
    let at = parent.join(name);
    let action = if folder {
        Action::NewFolder { at: at.clone() }
    } else {
        Action::NewFile { at: at.clone() }
    };
    if let Err(bad) = names::check(name) {
        return Step::blocked(action, Blocked::BadName(bad));
    }
    let mut step = Step::ready(action, None);
    if exists(fs, &at) {
        step.blocked = Some(Blocked::NameTaken);
        step.existing = fs.metadata(&at).ok();
    }
    step
}

/// "Move to new folder": the new folder's step first, then one move into it per item. If the
/// folder can't be made (its name is taken or not allowed), every item is blocked too: nothing
/// moves. The folder is new, so names can only clash among the items themselves (from
/// different folders): a later one keeps both.
fn into_new_folder(sources: &[PathBuf], parent: &Path, name: &str, fs: &dyn Fs) -> Vec<Step> {
    let folder_step = new_item(parent, name, true, fs);
    let folder = parent.join(name);
    let made = folder_step.blocked.is_none();
    let mut steps = vec![folder_step];
    let mut claimed: HashSet<OsString> = HashSet::new();
    for source in sources {
        let Some(item_name) = source.file_name() else {
            let action = Action::Move {
                from: source.clone(),
                to: folder.clone(),
            };
            steps.push(Step::blocked(action, Blocked::Missing));
            continue;
        };
        let action = Action::Move {
            from: source.clone(),
            to: folder.join(item_name),
        };
        if !made {
            steps.push(Step::blocked(action, Blocked::NoFolder));
            continue;
        }
        let incoming = match look(fs, source) {
            Ok(entry) => entry,
            Err(why) => {
                steps.push(Step::blocked(action, why));
                continue;
            }
        };
        if paths::is_within(&folder, source) {
            steps.push(Step::blocked(action, Blocked::IntoItself));
            continue;
        }
        let is_folder = incoming.kind != EntryKind::File;
        let mut step = Step::ready(action, Some(incoming));
        if claimed.contains(&paths::part(item_name)) {
            let other =
                names::free_numbered(item_name, is_folder, |n| claimed.contains(&paths::part(n)));
            match other {
                Some(other) => step.action = step.action.retarget(folder.join(other)),
                None => step.blocked = Some(Blocked::NameTaken),
            }
        }
        if let Some(target) = step.action.target().and_then(Path::file_name) {
            claimed.insert(paths::part(target));
        }
        steps.push(step);
    }
    steps
}

/// One step per shortcut. Shortcuts never clash, as in Explorer: each gets the first free name
/// ("report.pdf - Shortcut (2).lnk"), and one whose name is taken by the time it's made keeps
/// both too (it's answered "keep both" in advance).
fn shortcuts(items: &[PathBuf], dest: &Path, fs: &dyn Fs) -> Result<Vec<Step>, FsError> {
    let mut taken: HashSet<OsString> = fs
        .read_dir(dest)?
        .iter()
        .map(|e| paths::part(&e.real_name()))
        .collect();
    let steps = items
        .iter()
        .map(|item| {
            let make = |at: PathBuf| Action::NewShortcut {
                at,
                leads_to: item.clone(),
            };
            // The item must be there; it's only read (so it isn't the step's `incoming`, which
            // would count its size as work and name the shortcut as a folder).
            if let Err(why) = look(fs, item) {
                return Step::blocked(make(dest.join(names::shortcut_name(item, 1))), why);
            }
            let name = names::first_free(
                |n| names::shortcut_name(item, n),
                |n| taken.contains(&paths::part(n)),
            );
            let Some(name) = name else {
                return Step::blocked(
                    make(dest.join(names::shortcut_name(item, 1))),
                    Blocked::NameTaken,
                );
            };
            taken.insert(paths::part(&name));
            let action = make(dest.join(&name));
            if let Err(bad) = names::check(&name.to_string_lossy()) {
                return Step::blocked(action, Blocked::BadName(bad));
            }
            Step {
                choice: Some(Choice::KeepBoth),
                ..Step::ready(action, None)
            }
        })
        .collect();
    Ok(steps)
}

fn removal(items: &[PathBuf], permanently: bool, fs: &dyn Fs) -> Vec<Step> {
    items
        .iter()
        .map(|item| {
            let action = if permanently {
                Action::Delete { item: item.clone() }
            } else {
                Action::Recycle { item: item.clone() }
            };
            match look(fs, item) {
                Ok(entry) => Step::ready(action, Some(entry)),
                Err(why) => Step::blocked(action, why),
            }
        })
        .collect()
}
