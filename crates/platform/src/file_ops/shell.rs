//! [`ShellWriter`]: carries out file operations with Windows' own engine (`IFileOperation`), the
//! one Explorer uses, so copies keep everything Explorer keeps and Windows' own rules apply.
//!
//! The engine is told never to show its own windows (Shile shows progress and errors itself)
//! and never to replace anything: on a clash it picks a free name ("a (2).txt"), keeping the
//! [`Writer`] contract. Recycling never quietly becomes a permanent delete (see [`super::sink`]):
//! for an item too big for the Recycle Bin Windows asks first, in the one window of its own.
//! A permanent delete (of an item, or of one in the Recycle Bin) is only ever asked for after the
//! user confirmed it in Shile (rule S1).
//!
//! Each batch is one engine run with a listener per action, so every action gets its own result.
//! A target that's already taken is refused before Windows sees it. If Windows gives up on a
//! batch part-way, the actions it never started are tried again in a new run; ones it started but
//! didn't finish are reported as failed (or stopped part-way through), never repeated. An action
//! Windows said nothing about is judged from the disk before it's ever tried again.

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use shile_core::FsError;
use shile_core::file_ops::{Action, Done, Progress, Writer, paths};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI,
    FOF_RENAMEONCOLLISION, FOF_SILENT, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IShellItem, SHCreateItemFromParsingName,
};
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::core::PCWSTR;

use super::recycle_bin::BinItems;
use super::removal;
use super::sink::{Expect, ItemSink, OverallSink, Slot};
use crate::errors::to_fs_error;
use crate::window_frame::WindowId;

/// Carries out file operations with Windows' engine. Use it on a thread with COM set up for
/// windows (the file-operation worker, [`super::Engine`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct ShellWriter {
    /// The window any question Windows still asks belongs to.
    pub owner: Option<WindowId>,
}

/// Where one action's result lands, shared with its listener.
type SharedSlot = Arc<Mutex<Slot>>;

/// Which engine settings an action needs; one engine run only has one set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Copy, move, rename, create, restore: never replace, pick a free name on a clash.
    Change,
    /// To the Recycle Bin, without asking "are you sure?" (Delete doesn't ask, as in Explorer).
    Recycle,
    /// For good, already confirmed in Shile.
    Delete,
    /// Shortcut files: made by Shile with Windows' shortcut object ([`super::shortcut`]), not
    /// by the engine, which can't make them.
    Shortcut,
    /// Marks and download notes, changed by Shile where the item is ([`super::in_place`]); the
    /// engine can't change them.
    InPlace,
}

impl Mode {
    fn of(action: &Action) -> Self {
        match action {
            Action::Recycle { .. } => Self::Recycle,
            Action::Delete { .. } | Action::Purge { .. } => Self::Delete,
            Action::NewShortcut { .. } => Self::Shortcut,
            Action::SetMark { .. } | Action::Unblock { .. } | Action::Block { .. } => Self::InPlace,
            _ => Self::Change,
        }
    }

    fn flags(self) -> FILEOPERATION_FLAGS {
        // Silent: no Windows progress window. No error windows: Shile reports errors itself.
        let quiet = FOF_SILENT | FOF_NOERRORUI;
        match self {
            Self::Change => quiet | FOF_NOCONFIRMMKDIR | FOF_RENAMEONCOLLISION,
            // "No confirmation" skips "are you sure?"; with the nuke warning Windows still asks
            // before deleting for good an item too big for the Bin. Never drop that flag: the
            // item listener can't tell such an item beforehand (rule S1).
            Self::Recycle => {
                quiet
                    | FOF_ALLOWUNDO
                    | FOFX_RECYCLEONDELETE
                    | FOF_NOCONFIRMATION
                    | FOF_WANTNUKEWARNING
            }
            Self::Delete => quiet | FOF_NOCONFIRMATION,
            // Never given to the engine.
            Self::Shortcut | Self::InPlace => quiet,
        }
    }
}

impl Writer for ShellWriter {
    fn perform(
        &self,
        actions: &[Action],
        progress: &Arc<dyn Progress>,
    ) -> Vec<Result<Done, FsError>> {
        crate::shell_open::com();
        let mut results: Vec<Option<Result<Done, FsError>>> = vec![None; actions.len()];
        let mut start = 0;
        while start < actions.len() {
            let mode = Mode::of(&actions[start]);
            let len = group_len(&actions[start..], mode);
            let end = start + len;
            if mode == Mode::Shortcut {
                shortcuts(&actions[start..end], progress, &mut results[start..end]);
                start = end;
                continue;
            }
            if mode == Mode::InPlace {
                in_place(&actions[start..end], progress, &mut results[start..end]);
                start = end;
                continue;
            }
            self.group(
                &actions[start..end],
                mode,
                progress,
                &mut results[start..end],
            );
            start = end;
        }
        // Items that have left the Recycle Bin: their records go too.
        for (action, result) in actions.iter().zip(&results) {
            if let (Action::Restore { bin_id, .. } | Action::Purge { bin_id }, Some(Ok(_))) =
                (action, result)
            {
                super::recycle_bin::forget_record(bin_id);
            }
        }
        results
            .into_iter()
            .map(|r| r.unwrap_or(Err(FsError::Cancelled)))
            .collect()
    }
}

/// Makes each shortcut in `actions` (all [`Action::NewShortcut`]), one by one, until the user
/// stops the work.
fn shortcuts(
    actions: &[Action],
    progress: &Arc<dyn Progress>,
    results: &mut [Option<Result<Done, FsError>>],
) {
    let total = actions.len() as u64;
    for (n, (action, result)) in actions.iter().zip(results.iter_mut()).enumerate() {
        progress.hold();
        if progress.stopped() {
            *result = Some(Err(FsError::Cancelled));
            continue;
        }
        let Action::NewShortcut { at, leads_to } = action else {
            *result = Some(Err(FsError::Other("not a shortcut".to_owned())));
            continue;
        };
        progress.item(at);
        *result = Some(super::shortcut::make(at, leads_to));
        progress.amount(n as u64 + 1, total);
    }
}

/// Changes each item in `actions` where it is (all in-place actions), one by one, until the user
/// stops the work.
fn in_place(
    actions: &[Action],
    progress: &Arc<dyn Progress>,
    results: &mut [Option<Result<Done, FsError>>],
) {
    let total = actions.len() as u64;
    for (n, (action, result)) in actions.iter().zip(results.iter_mut()).enumerate() {
        progress.hold();
        if progress.stopped() {
            *result = Some(Err(FsError::Cancelled));
            continue;
        }
        if let Some(item) = action.in_place() {
            progress.item(item);
        }
        *result = Some(
            super::in_place::perform(action)
                .unwrap_or_else(|| Err(FsError::Other("not an in-place change".to_owned()))),
        );
        progress.amount(n as u64 + 1, total);
    }
}

/// How many of `actions`, from the first, go to Windows in one run: those that share `mode`,
/// up to (not including) one going into a folder an earlier one in the run makes or brings back.
/// Windows looks up every destination folder before it starts, so that one would be "not found"
/// (undoing a merge brings an emptied folder back, then moves its items home into it).
fn group_len(actions: &[Action], mode: Mode) -> usize {
    let mut made: HashSet<Vec<OsString>> = HashSet::new();
    actions
        .iter()
        .take_while(|a| {
            if Mode::of(a) != mode {
                return false;
            }
            let into_made = a
                .target()
                .is_some_and(|target| paths::inside_any(target, &made));
            made.extend(a.target().map(paths::key));
            !into_made
        })
        .count()
}

impl ShellWriter {
    /// Runs actions that share one mode, trying again with the ones Windows never started.
    fn group(
        &self,
        actions: &[Action],
        mode: Mode,
        progress: &Arc<dyn Progress>,
        results: &mut [Option<Result<Done, FsError>>],
    ) {
        loop {
            let pending: Vec<usize> = (0..actions.len())
                .filter(|&i| results[i].is_none())
                .collect();
            if pending.is_empty() {
                return;
            }
            if progress.stopped() {
                for i in pending {
                    results[i] = Some(Err(FsError::Cancelled));
                }
                return;
            }
            let (slots, run_error) = self.run_once(actions, &pending, mode, progress);
            let stopped = progress.stopped();
            let mut moved_on = false;
            for (i, slot) in slots {
                let slot = slot.lock();
                if let Some((item, recycling)) = removed_item(&actions[i]) {
                    let error = run_error.as_ref();
                    let ended = removal::ended(&slot, item, recycling, stopped, error)
                        .or_else(|| evident(&actions[i], error));
                    if let Some(result) = ended {
                        results[i] = Some(result);
                        moved_on = true;
                    }
                    continue;
                }
                // Something inside it failed or was stopped: it isn't all there.
                let inner_failure = slot.inner_error.clone().map(|e| match e {
                    FsError::Cancelled => FsError::Interrupted,
                    e => e,
                });
                let ended = match &slot.result {
                    Some(Ok(_)) if inner_failure.is_some() => inner_failure.clone().map(Err),
                    // Stopped after work inside it had begun: part of it may be done.
                    Some(Err(FsError::Cancelled)) if slot.inner => Some(Err(FsError::Interrupted)),
                    Some(result) => Some(result.clone()),
                    // Stopped before anything inside it began: nothing of it was done.
                    None if stopped && !slot.inner => Some(Err(FsError::Cancelled)),
                    // Started but never finished: report it, never try it twice.
                    None if slot.started || slot.inner => Some(Err(if stopped {
                        FsError::Interrupted
                    } else {
                        run_error.clone().unwrap_or_else(|| {
                            FsError::Other("Windows didn't finish it".to_owned())
                        })
                    })),
                    // Windows said nothing about it: the disk says whether it was done.
                    None => evident(&actions[i], run_error.as_ref()),
                };
                if let Some(result) = ended {
                    results[i] = Some(result);
                    moved_on = true;
                }
            }
            if !moved_on {
                // Windows started none of them: give each the reason and stop trying.
                let error = run_error
                    .unwrap_or_else(|| FsError::Other("Windows didn't start it".to_owned()));
                for i in pending {
                    results[i].get_or_insert_with(|| Err(error.clone()));
                }
                return;
            }
        }
    }

    /// One engine run over the actions at `pending`. Returns each action's slot, and the error the
    /// run as a whole ended with, if any.
    fn run_once(
        &self,
        actions: &[Action],
        pending: &[usize],
        mode: Mode,
        progress: &Arc<dyn Progress>,
    ) -> (Vec<(usize, SharedSlot)>, Option<FsError>) {
        let failed_slot = |e: FsError| {
            Arc::new(Mutex::new(Slot {
                started: true,
                result: Some(Err(e)),
                ..Slot::default()
            }))
        };
        // SAFETY: creating Windows' file-operation object on a thread with COM set up.
        let op: IFileOperation = match unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        {
            Ok(op) => op,
            Err(e) => {
                let error = to_fs_error(&e);
                let slots = pending
                    .iter()
                    .map(|&i| (i, failed_slot(error.clone())))
                    .collect();
                return (slots, Some(error));
            }
        };
        let overall = OverallSink::create(progress.clone());
        // SAFETY: `op` is live; the flags are valid file-operation flags; the window handle (if
        // any) is a window of ours; `overall` is a live listener, removed again below.
        let cookie = unsafe {
            if let Err(e) = op.SetOperationFlags(mode.flags()) {
                log::warn!("file operation flags refused: {e}");
            }
            // One that has closed meanwhile (Shile goes on in the background) can't hold a
            // question: Windows would take that for a "no" without asking.
            if let Some(owner) = self.owner.map(|w| HWND(w.0 as *mut core::ffi::c_void))
                && IsWindow(Some(owner)).as_bool()
            {
                let _owner_set = op.SetOwnerWindow(owner);
            }
            op.Advise(&overall).ok()
        };
        // Items in the Recycle Bin this run works on, found in one go.
        let bin_ids: Vec<&str> = pending
            .iter()
            .filter_map(|&i| match &actions[i] {
                Action::Restore { bin_id, .. } | Action::Purge { bin_id } => Some(bin_id.as_str()),
                _ => None,
            })
            .collect();
        let bin = super::recycle_bin::find_all(&bin_ids).unwrap_or_else(|e| {
            log::warn!("couldn't look through the Recycle Bin: {e}");
            BinItems::new()
        });
        // Names passed to Windows, kept alive until the run is over.
        let mut names: Vec<Vec<u16>> = Vec::new();
        // Items earlier actions of this run move away. An action aimed at one of their names
        // waits for the next run, after that move has really happened, and its target is
        // checked again then: if the move failed, the name is still taken and it's refused.
        let mut freed: HashSet<Vec<OsString>> = HashSet::new();
        let mut slots: Vec<(usize, SharedSlot)> = Vec::new();
        for &i in pending {
            let action = &actions[i];
            let waits = action
                .target()
                .is_some_and(|t| freed.contains(&paths::key(t)));
            if waits {
                // So does whatever is aimed at its own name (3 → 4, 2 → 3, 1 → 2).
                freed.extend(leaving(action));
                continue;
            }
            let slot = match target_state(action) {
                Target::Taken => failed_slot(FsError::AlreadyExists),
                Target::Free => {
                    freed.extend(leaving(action));
                    queue(&op, action, &bin, &mut names)
                        .unwrap_or_else(|e| failed_slot(to_fs_error(&e)))
                }
            };
            slots.push((i, slot));
        }
        // SAFETY: `op` is live and every item, folder, name and listener queued on it is still
        // alive (held by `op` or kept in `names`).
        let run_error = unsafe {
            let result = op.PerformOperations();
            if let Some(cookie) = cookie {
                let _removed = op.Unadvise(cookie);
            }
            result.err().map(|e| to_fs_error(&e))
        };
        drop(names);
        (slots, run_error)
    }
}

/// The item an action removes, and whether it's to go to the Recycle Bin; `None` for other work.
fn removed_item(action: &Action) -> Option<(&Path, bool)> {
    match action {
        Action::Recycle { item } => Some((item, true)),
        Action::Delete { item } => Some((item, false)),
        Action::Purge { bin_id } => Some((Path::new(bin_id), false)),
        _ => None,
    }
}

/// The place an action's item leaves, ready to compare, if it leaves one.
fn leaving(action: &Action) -> Option<Vec<OsString>> {
    match action {
        Action::Move { from, .. } | Action::Rename { from, .. } => Some(paths::key(from)),
        _ => None,
    }
}

/// Whether an action's target is free.
enum Target {
    Free,
    Taken,
}

/// Whether the action's target is already taken. Such an action is never given to Windows while
/// it is: Windows would pick another name for it, and if it then didn't say which, the item
/// already there could be taken for the new one. A rename that only changes letter case is aimed
/// at the item itself, so it's never taken.
fn target_state(action: &Action) -> Target {
    let case_change = matches!(action, Action::Rename { from, to } if paths::same(from, to));
    if !case_change && action.target().is_some_and(exists) {
        Target::Taken
    } else {
        Target::Free
    }
}

/// What the disk shows about an action Windows said nothing about at all (it never matched any
/// of Windows' reports to the action), so an action is never done twice. `None` if there's no
/// sign of it: Windows never started it, and it can be tried again.
fn evident(action: &Action, run_error: Option<&FsError>) -> Option<Result<Done, FsError>> {
    let (any, all, path) = match action {
        // A change of letter case leaves no sign; doing it again does no harm.
        Action::Rename { from, to } if paths::same(from, to) => return None,
        Action::Move { from, to } | Action::Rename { from, to } => {
            let (arrived, left) = (exists(to), !exists(from));
            (arrived || left, arrived && left, to)
        }
        Action::Copy { to, .. }
        | Action::Restore { to, .. }
        | Action::NewFolder { at: to }
        | Action::NewFile { at: to }
        | Action::NewShortcut { at: to, .. } => (exists(to), exists(to), to),
        Action::Recycle { item } | Action::Delete { item } => {
            let gone = removal::is_gone(item);
            (gone, gone, item)
        }
        // Gone from the Bin: deleted, whatever else went wrong in the run.
        Action::Purge { bin_id } => {
            return removal::is_gone(Path::new(bin_id)).then(|| Ok(Done::at(bin_id)));
        }
        // Done by `in_place`, never queued on the engine: it always says how it went.
        Action::SetMark { .. } | Action::Unblock { .. } | Action::Block { .. } => return None,
    };
    if !any {
        return None;
    }
    if matches!(action, Action::Recycle { .. }) {
        // Gone, but with no word from Windows Shile can't promise it's in the Recycle Bin.
        return Some(Err(FsError::GoneUnconfirmed));
    }
    Some(match run_error {
        None if all => Ok(Done::at(path.clone())),
        error => Err(error.cloned().unwrap_or(FsError::Interrupted)),
    })
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Queues one action on `op`, with its own listener. Returns where its result will land.
fn queue(
    op: &IFileOperation,
    action: &Action,
    bin: &BinItems,
    names: &mut Vec<Vec<u16>>,
) -> windows::core::Result<SharedSlot> {
    let mut name_of = |path: &Path| -> PCWSTR {
        let wide: Vec<u16> = path
            .file_name()
            .unwrap_or_default()
            .encode_wide()
            .chain([0])
            .collect();
        let ptr = PCWSTR(wide.as_ptr());
        names.push(wide);
        ptr
    };
    // SAFETY: for every call below, `op` is live; every item, folder and listener passed is a
    // live COM object; every name points into `names`, which outlives the run.
    unsafe {
        match action {
            Action::Copy { from, to } | Action::Move { from, to } => {
                let item = shell_item(from)?;
                let folder = shell_item(parent(to))?;
                let (sink, slot) =
                    ItemSink::create(Some(item.clone()), to.clone(), Expect::Arrives);
                let name = name_of(to);
                if matches!(action, Action::Copy { .. }) {
                    op.CopyItem(&item, &folder, name, &sink)?;
                } else {
                    op.MoveItem(&item, &folder, name, &sink)?;
                }
                Ok(slot)
            }
            Action::Rename { from, to } => {
                let item = shell_item(from)?;
                let (sink, slot) =
                    ItemSink::create(Some(item.clone()), to.clone(), Expect::Arrives);
                op.RenameItem(&item, name_of(to), &sink)?;
                Ok(slot)
            }
            Action::NewFolder { at } | Action::NewFile { at } => {
                let folder = shell_item(parent(at))?;
                let attributes = if matches!(action, Action::NewFolder { .. }) {
                    FILE_ATTRIBUTE_DIRECTORY
                } else {
                    FILE_ATTRIBUTE_NORMAL
                };
                let (sink, slot) = ItemSink::create(None, at.clone(), Expect::Arrives);
                op.NewItem(&folder, attributes.0, name_of(at), PCWSTR::null(), &sink)?;
                Ok(slot)
            }
            Action::Recycle { item: path } | Action::Delete { item: path } => {
                let item = shell_item(path)?;
                let expect = if matches!(action, Action::Recycle { .. }) {
                    Expect::Recycled
                } else {
                    Expect::Removed
                };
                let (sink, slot) = ItemSink::create(Some(item.clone()), path.clone(), expect);
                op.DeleteItem(&item, &sink)?;
                Ok(slot)
            }
            // Made by `shortcuts` or `in_place`, never queued on the engine.
            Action::NewShortcut { .. }
            | Action::SetMark { .. }
            | Action::Unblock { .. }
            | Action::Block { .. } => Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_NOTIMPL,
            )),
            Action::Restore { bin_id, to } => {
                let item = super::recycle_bin::item(bin, bin_id)?;
                let folder = shell_item(parent(to))?;
                let (sink, slot) =
                    ItemSink::create(Some(item.clone()), to.clone(), Expect::Arrives);
                op.MoveItem(&item, &folder, name_of(to), &sink)?;
                Ok(slot)
            }
            // The Bin's own item, so Windows' record of it goes too. Mode `Delete`: for good.
            Action::Purge { bin_id } => {
                let item = super::recycle_bin::item(bin, bin_id)?;
                let (sink, slot) =
                    ItemSink::create(Some(item.clone()), bin_id.into(), Expect::Removed);
                op.DeleteItem(&item, &sink)?;
                Ok(slot)
            }
        }
    }
}

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// The shell item for a path (or a Recycle Bin id).
fn shell_item(path: &Path) -> windows::core::Result<IShellItem> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a null-terminated string that lives until the call returns.
    unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn has(flags: FILEOPERATION_FLAGS, wanted: FILEOPERATION_FLAGS) -> bool {
        flags.0 & wanted.0 == wanted.0
    }

    /// Rule S2: "no confirmation" means "yes to everything", replace included, so the engine
    /// runs that copy, move, rename or restore must never get it; on a clash it picks a free name.
    #[test]
    fn changes_never_replace_anything() {
        let change = Mode::Change.flags();
        assert!(has(change, FOF_RENAMEONCOLLISION));
        assert!(!has(change, FOF_NOCONFIRMATION));
    }

    /// Rule S1: recycling keeps the item in the Bin, and Windows stops before anything that
    /// can't go there would be deleted for good.
    #[test]
    fn recycling_goes_to_the_bin_and_warns_before_deleting_for_good() {
        let recycle = Mode::Recycle.flags();
        assert!(has(recycle, FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE));
        assert!(has(recycle, FOF_WANTNUKEWARNING));
        assert!(!has(Mode::Delete.flags(), FOF_ALLOWUNDO));
    }

    /// Rule S1: only a delete for good (asked in Shile first) runs without the Bin, and it never
    /// shares an engine run with anything else.
    #[test]
    fn only_deletes_for_good_run_without_the_bin() {
        let path = || PathBuf::from(r"C:\sandbox\a.txt");
        let bin_id = r"C:\$Recycle.Bin\S-1\$RAB12.txt".to_owned();
        let others = [
            Action::Copy {
                from: path(),
                to: path(),
            },
            Action::Move {
                from: path(),
                to: path(),
            },
            Action::Rename {
                from: path(),
                to: path(),
            },
            Action::NewFolder { at: path() },
            Action::NewFile { at: path() },
            Action::Restore {
                bin_id: bin_id.clone(),
                to: path(),
            },
        ];
        for action in &others {
            assert_eq!(Mode::of(action), Mode::Change, "{action:?}");
        }
        assert_eq!(Mode::of(&Action::Recycle { item: path() }), Mode::Recycle);
        assert_eq!(Mode::of(&Action::Delete { item: path() }), Mode::Delete);
        assert_eq!(Mode::of(&Action::Purge { bin_id }), Mode::Delete);
        let mixed = [
            Action::Recycle { item: path() },
            Action::Delete { item: path() },
        ];
        assert_eq!(group_len(&mixed, Mode::Recycle), 1);
    }
}
