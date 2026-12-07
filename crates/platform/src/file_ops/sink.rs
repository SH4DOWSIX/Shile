//! The listeners Windows' file engine reports to while it works.
//!
//! - [`ItemSink`]: one per action. Notes when Windows starts that item and what became of it
//!   (where the new item is, or the error), matching Windows' reports to the item by comparing
//!   shell items (or, failing that, paths). Reports about the files inside a copied folder only
//!   note that work inside it began and whether any of it failed: Windows calls a folder done as
//!   soon as it's made, before what's in it.
//! - [`OverallSink`]: one per batch. Passes progress on, holds the batch while the user has paused
//!   it, and stops it when they ask.
//!
//! For a recycle, [`ItemSink`] refuses an item in a place without a Recycle Bin, so nothing is ever
//! deleted for good by accident (rule S1); the caller reports that instead. An item too big for the
//! Bin isn't known here beforehand: Windows itself asks whether to delete it for good, and after a
//! yes its report names no item in the Bin (or, for a folder, never comes: [`super::removal`]).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use shile_core::FsError;
use shile_core::file_ops::{Binned, Done, Progress, paths};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    COPYENGINE_E_USER_CANCELLED, COPYENGINE_S_NOT_HANDLED, COPYENGINE_S_PENDING,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SICHINT_CANONICAL,
    SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, PCWSTR, Ref, implement};

use super::removal::is_gone;
use crate::errors::from_hresult;
use crate::windows_drop::{Spelling, respelled};

/// What Windows said about one action.
#[derive(Debug, Default)]
pub(super) struct Slot {
    /// Windows began work on it.
    pub started: bool,
    /// How it ended, once Windows said.
    pub result: Option<Result<Done, FsError>>,
    /// Shile refused it (an item that can't be recycled): its result stays that refusal.
    pub refused: bool,
    /// Windows took on deleting it for good by emptying it (a folder), and won't report the end
    /// of it. Done if it's gone afterwards ([`super::removal`]).
    pub emptying: bool,
    /// Something inside an item being removed is gone already.
    pub removed_inside: bool,
    /// Windows reported work on something inside the item (a file in a copied folder), so if
    /// it's stopped, part of it may be done.
    pub inner: bool,
    /// The first thing inside the item that failed or was stopped. Windows reports a copied or
    /// moved folder as done as soon as the folder itself is made, *before* what's in it, so this
    /// is what says the folder isn't all there.
    pub inner_error: Option<FsError>,
}

/// How an action's result is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Expect {
    /// Something new appears at the target (copy, move, rename, new item, restore).
    Arrives,
    /// The item goes to the Recycle Bin, and only there.
    Recycled,
    /// The item is deleted for good.
    Removed,
}

/// Hears about one action.
#[implement(IFileOperationProgressSink)]
pub(super) struct ItemSink {
    /// The item acted on (`None` for a new item, whose reports are all about it).
    source: Option<IShellItem>,
    /// Its path, when it has one: a second way to know a report is about it.
    source_path: Option<PathBuf>,
    /// The target asked for (or, for a removal, the item's own path).
    path: PathBuf,
    expect: Expect,
    slot: Arc<Mutex<Slot>>,
}

impl ItemSink {
    /// A listener for one action, and the slot its result lands in.
    pub fn create(
        source: Option<IShellItem>,
        path: PathBuf,
        expect: Expect,
    ) -> (IFileOperationProgressSink, Arc<Mutex<Slot>>) {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let source_path = source
            .as_ref()
            .and_then(|s| name_of(s, SIGDN_FILESYSPATH))
            .map(PathBuf::from);
        let sink = Self {
            source,
            source_path,
            path,
            expect,
            slot: slot.clone(),
        };
        (sink.into(), slot)
    }

    /// Whether a report is about this action's own item (rather than something inside it):
    /// the same shell item, or failing that, the same path.
    fn is_mine(&self, item: &Ref<IShellItem>) -> bool {
        match (&self.source, item.as_ref()) {
            (None, _) => true,
            (Some(mine), Some(theirs)) => {
                // SAFETY: both are live shell items for the length of the call.
                let order = unsafe { mine.Compare(theirs, SICHINT_CANONICAL.0 as u32) };
                order == Ok(0)
                    || self.source_path.as_ref().is_some_and(|path| {
                        name_of(theirs, SIGDN_FILESYSPATH)
                            .is_some_and(|their_path| paths::same(path, Path::new(&their_path)))
                    })
            }
            (Some(_), None) => false,
        }
    }

    fn started(&self, item: &Ref<IShellItem>) {
        if self.is_mine(item) {
            self.slot.lock().started = true;
        }
    }

    fn finished(&self, item: &Ref<IShellItem>, hr: HRESULT, created: &Ref<IShellItem>) {
        if self.is_mine(item) {
            self.settle(hr, created);
        } else {
            let mut slot = self.slot.lock();
            slot.inner = true;
            if hr.is_err() && slot.inner_error.is_none() {
                slot.inner_error = Some(from_hresult(hr));
            }
            // Asked of the disk: Windows also calls a skipped item a success.
            if hr.is_ok() && self.expect != Expect::Arrives && !slot.removed_inside {
                slot.removed_inside = item
                    .as_ref()
                    .and_then(|i| name_of(i, SIGDN_FILESYSPATH))
                    .is_some_and(|path| is_gone(Path::new(&path)));
            }
        }
    }

    /// Records Windows' word on the item. Its last word counts: a folder is reported once as
    /// "not handled yet" while it's being emptied, and again when it's done. A refusal of ours
    /// (see `PreDeleteItem`) stands.
    fn settle(&self, hr: HRESULT, created: &Ref<IShellItem>) {
        if matches!(hr, COPYENGINE_S_NOT_HANDLED | COPYENGINE_S_PENDING) {
            let mut slot = self.slot.lock();
            slot.started = true;
            slot.emptying = self.expect != Expect::Arrives;
            return;
        }
        let result = self.judge(hr, created.as_ref());
        let mut slot = self.slot.lock();
        slot.started = true;
        if !slot.refused {
            slot.result = Some(result);
        }
    }

    fn judge(&self, hr: HRESULT, created: Option<&IShellItem>) -> Result<Done, FsError> {
        if hr.is_err() {
            return Err(from_hresult(hr));
        }
        match self.expect {
            Expect::Arrives => {
                // Where the item really went (Windows may have picked a free name). If Windows
                // doesn't say, it's the target asked for: that was free when the work was queued
                // (see `shell::queue`), so whatever is there now is this item.
                let path = created
                    .and_then(|c| name_of(c, SIGDN_FILESYSPATH))
                    .map_or_else(|| self.path.clone(), |p| as_asked(p.into(), &self.path));
                if path.symlink_metadata().is_err() {
                    // Windows skipped it (a "skip" in one of its own prompts, say).
                    return Err(FsError::Cancelled);
                }
                Ok(Done::at(path))
            }
            Expect::Recycled | Expect::Removed => {
                if self.path.symlink_metadata().is_ok() {
                    return Err(FsError::Cancelled);
                }
                // Windows names the item now in the Bin; if it names none, the item was deleted
                // for good (too big for the Bin, and the user said yes when Windows asked).
                let bin = match created {
                    Some(binned) if self.expect == Expect::Recycled => {
                        name_of(binned, SIGDN_DESKTOPABSOLUTEPARSING)
                            .and_then(|id| id.into_string().ok())
                            .map_or(Binned::Unknown, Binned::Id)
                    }
                    _ => Binned::No,
                };
                Ok(Done {
                    path: self.path.clone(),
                    bin,
                })
            }
        }
    }
}

/// `reported` (where Windows says an item went) with its folder spelled as in `asked`, if it's the
/// same folder: one reached by its short name (`C:\LONGNA~1`) is reported in full. Undo and the
/// steps after this one compare paths, so an operation keeps to one spelling.
fn as_asked(reported: PathBuf, asked: &Path) -> PathBuf {
    let (Some(folder), Some(name), Some(asked)) =
        (reported.parent(), reported.file_name(), asked.parent())
    else {
        return reported;
    };
    if paths::same(folder, asked) {
        return reported;
    }
    let in_full = |folder: &Path| respelled(folder, Spelling::Long);
    match (in_full(folder), in_full(asked)) {
        (Some(a), Some(b)) if paths::same(&a, &b) => asked.join(name),
        _ => reported,
    }
}

/// A shell item's name in the given form.
pub(super) fn name_of(item: &IShellItem, form: SIGDN) -> Option<OsString> {
    // SAFETY: `item` is a live shell item; the returned string is ours to free, which we do once
    // it's copied.
    unsafe {
        let text = item.GetDisplayName(form).ok()?;
        let name = OsString::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0 as *const _));
        Some(name)
    }
}

/// An error that makes Windows drop the item (and, from the overall listener, the batch).
fn refuse() -> windows::core::Error {
    windows::core::Error::from(COPYENGINE_E_USER_CANCELLED)
}

impl IFileOperationProgressSink_Impl for ItemSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.started(&item);
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.finished(&item, hr, &created);
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.started(&item);
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.finished(&item, hr, &created);
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.started(&item);
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.finished(&item, hr, &created);
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        if !self.is_mine(&item) {
            return Ok(());
        }
        self.started(&item);
        let recyclable = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        if self.expect == Expect::Recycled && !recyclable {
            // Windows would delete it for good: refuse (rule S1).
            log::warn!(
                "Windows can't recycle {}; left in place",
                self.path.display()
            );
            let mut slot = self.slot.lock();
            slot.result = Some(Err(FsError::Other(
                "it can't go to the Recycle Bin".to_owned(),
            )));
            slot.refused = true;
            return Err(refuse());
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.finished(&item, hr, &created);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        self.slot.lock().started = true;
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.settle(hr, &created);
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Hears about a whole batch: passes progress on, and stops the work when the user asks.
#[implement(IFileOperationProgressSink)]
pub(super) struct OverallSink {
    progress: Arc<dyn Progress>,
}

impl OverallSink {
    /// A listener for a whole batch.
    pub fn create(progress: Arc<dyn Progress>) -> IFileOperationProgressSink {
        Self { progress }.into()
    }

    /// Notes the item about to be worked on; refuses it if the user has stopped the work.
    fn next(&self, item: &Ref<IShellItem>) -> windows::core::Result<()> {
        self.progress.hold();
        if self.progress.stopped() {
            return Err(refuse());
        }
        if let Some(path) = item.as_ref().and_then(|i| name_of(i, SIGDN_FILESYSPATH)) {
            self.progress.item(Path::new(&path));
        }
        Ok(())
    }
}

impl IFileOperationProgressSink_Impl for OverallSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.next(&item)
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.next(&item)
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.next(&item)
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, item: Ref<IShellItem>) -> windows::core::Result<()> {
        self.next(&item)
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        if self.progress.stopped() {
            return Err(refuse());
        }
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, total: u32, done: u32) -> windows::core::Result<()> {
        self.progress.amount(u64::from(done), u64::from(total));
        // Holding Windows here pauses it, even part-way through a big file.
        self.progress.hold();
        if self.progress.stopped() {
            return Err(refuse());
        }
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}
