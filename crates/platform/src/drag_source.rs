//! Dragging files out of a Shile window (Phase 3 task 9b): Windows' own drag, started the way
//! Explorer starts it, so the files reach Explorer, the desktop, other programs, other Shile
//! windows and Shile itself (through [`crate::drop_target`]) exactly as Explorer's would.
//!
//! It comes in two steps. [`find_items`] looks the items up (which reads the disk, or the
//! network: run it on a helper thread). [`drag_files`] then asks Windows for the shell's own
//! description of them (the data object Explorer hands out: the file list, the items themselves,
//! their names and pictures) and runs the drag with it. Windows draws the drag's picture and the
//! captions under it, and ends the drag when the button comes up (a drop) or Escape is pressed
//! (nothing happens).
//!
//! **Shile never deletes anything after a drag** (S1): a place that takes a move (Explorer, say)
//! does the move itself. A program that answers "moved" expecting the source to delete its items
//! afterwards just gets a copy.
//!
//! Items from different folders (a drag from folders opened in the list, Phase 4 task 9) can't
//! share one folder's description; the desktop's (Windows' root) describes them instead, as for
//! search results.
//!
//! [`drag_files`] returns only once the drag is over: Windows runs its own message loop
//! meanwhile, which keeps the windows drawing and answering. Call it on the window's (UI)
//! thread, and never while the app's state is borrowed, or Shile itself can't take the drop.

use std::os::windows::ffi::OsStrExt as _;
use std::path::PathBuf;

use shile_core::drop_effect::{Effect, Effects};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject,
};
use windows::Win32::System::Ole::IDropSource;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IShellItem, SHCreateDataObject, SHCreateShellItemArrayFromIDLists,
    SHDoDragDrop, SHGetIDListFromObject, SHParseDisplayName,
};
use windows::core::PCWSTR;

use crate::drop_target::{effects_from, to_drop_effects};
use crate::window_frame::WindowId;

/// Windows' classic path limit, counting the closing nul: drag and drop stops there.
const MAX_PATH: usize = 260;

/// Why items couldn't be dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DragError {
    /// One of the items couldn't be found (moved or deleted meanwhile, say).
    Missing(String),
    /// A path is too long for Windows' drag and drop (260 characters).
    TooLong,
    /// Windows couldn't run the drag, or the program it was dropped on reported a failure.
    Drag(String),
}

/// Items looked up by [`find_items`], ready for [`drag_files`].
pub struct Items(ItemIds);

/// Looks `paths` up for a drag. Reads the disk (or the network): call it on a helper thread.
pub fn find_items(paths: &[PathBuf]) -> Result<Items, DragError> {
    if paths
        .iter()
        .any(|p| p.as_os_str().encode_wide().count() >= MAX_PATH)
    {
        return Err(DragError::TooLong);
    }
    // SAFETY: plain call; undone below only if it succeeded (on a thread already set up another
    // way it fails harmlessly, and the lookup still works there).
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let found = ItemIds::parse(paths).map(Items).map_err(DragError::Missing);
    if com {
        // SAFETY: matches the successful set-up above, on the same thread.
        unsafe { CoUninitialize() };
    }
    found
}

/// Drags `items` out of `window`, offering `allowed`, until the drag ends.
/// Returns what the place it was dropped on reports having done ([`Effect::None`] if cancelled
/// or refused; Shile does nothing more either way).
pub fn drag_files(window: WindowId, items: &Items, allowed: Effects) -> Result<Effect, DragError> {
    let pointers = items.0.pointers();
    if pointers.is_empty() {
        return Ok(Effect::None);
    }
    let hwnd = HWND(window.0 as *mut core::ffi::c_void);
    let failed = |e: windows::core::Error| DragError::Drag(e.message());
    // SAFETY: the item ids are live (freed only when `items` drops, after the drag); the calls
    // only read them. The drag runs on this (the window's, OLE) thread.
    unsafe {
        let array = SHCreateShellItemArrayFromIDLists(&pointers).map_err(failed)?;
        let data: IDataObject = match array.BindToHandler(None::<&IBindCtx>, &BHID_DataObject) {
            Ok(data) => data,
            // Items in different folders: described from the desktop, by their full ids.
            Err(e) => SHCreateDataObject(None, Some(&pointers), None::<&IDataObject>)
                .map_err(|also| DragError::Drag(format!("{}; {}", e.message(), also.message())))?,
        };
        // No drop source of our own: Windows' default one ends the drag as Explorer's does.
        let done = SHDoDragDrop(
            Some(hwnd),
            &data,
            None::<&IDropSource>,
            to_drop_effects(allowed),
        )
        .map_err(failed)?;
        Ok(reported(effects_from(done)))
    }
}

/// The mouse button a drag is made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    /// A right-button drag: the place it's let go on asks what to do (Explorer's menu).
    Right,
}

/// Whether `button` is down, as the window's messages so far have it (with the buttons swapped
/// for left-handed use, the one Windows treats as that button).
pub fn button_down(button: Button) -> bool {
    let key = match button {
        Button::Left => VK_LBUTTON,
        Button::Right => VK_RBUTTON,
    };
    // SAFETY: plain call reading this thread's input state.
    let state = unsafe { GetKeyState(i32::from(key.0)) };
    state < 0
}

/// The one effect a drop reports (Windows answers with one at most).
fn reported(effects: Effects) -> Effect {
    if effects.moving {
        Effect::Move
    } else if effects.copy {
        Effect::Copy
    } else if effects.link {
        Effect::Link
    } else {
        Effect::None
    }
}

/// The shell's ids for some items (each a full path from the desktop), freed when dropped.
pub(crate) struct ItemIds(Vec<*mut ITEMIDLIST>);

// SAFETY: the ids are plain memory from the COM allocator, owned only by this value; any thread
// may read and free them.
unsafe impl Send for ItemIds {}

impl ItemIds {
    /// The ids for `paths`; fails if Windows can't find one of them.
    pub(crate) fn parse(paths: &[PathBuf]) -> Result<Self, String> {
        let mut ids = Self(Vec::with_capacity(paths.len()));
        for path in paths {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: a nul-terminated name that outlives the call; `id` is written by it.
            unsafe {
                SHParseDisplayName(
                    PCWSTR(wide.as_ptr()),
                    None::<&IBindCtx>,
                    &raw mut id,
                    0,
                    None,
                )
            }
            .map_err(|e| format!("{}: {}", path.display(), e.message()))?;
            if id.is_null() {
                return Err(format!("{}: not found", path.display()));
            }
            ids.0.push(id);
        }
        Ok(ids)
    }

    /// The ids of shell items already found (the Recycle Bin's, say, which have no path of
    /// their own to look up).
    pub(crate) fn of_items(items: &[IShellItem]) -> Result<Self, String> {
        let mut ids = Self(Vec::with_capacity(items.len()));
        for item in items {
            // SAFETY: `item` is a live shell item; the id returned is ours, freed with `ids`.
            let id = unsafe { SHGetIDListFromObject(item) }.map_err(|e| e.message())?;
            if id.is_null() {
                return Err("an item without an id".to_owned());
            }
            ids.0.push(id);
        }
        Ok(ids)
    }

    pub(crate) fn pointers(&self) -> Vec<*const ITEMIDLIST> {
        self.0.iter().map(|id| id.cast_const()).collect()
    }
}

impl Drop for ItemIds {
    fn drop(&mut self) {
        for id in self.0.drain(..) {
            // SAFETY: each id was allocated by Windows for us and is freed once.
            unsafe { CoTaskMemFree(Some(id.cast_const().cast())) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_reports_one_effect() {
        let only = |copy, moving, link| Effects { copy, moving, link };
        assert_eq!(reported(only(false, false, false)), Effect::None);
        assert_eq!(reported(only(true, false, false)), Effect::Copy);
        assert_eq!(reported(only(false, true, false)), Effect::Move);
        assert_eq!(reported(only(false, false, true)), Effect::Link);
    }

    #[test]
    fn items_are_found_on_the_real_disk() {
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"x").expect("file");
        let ids = ItemIds::parse(&[file.clone(), dir.path().to_path_buf()]).expect("found");
        assert_eq!(ids.pointers().len(), 2);
        assert!(ItemIds::parse(&[dir.path().join("missing.txt")]).is_err());
        assert!(matches!(
            find_items(&[dir.path().join("missing.txt")]),
            Err(DragError::Missing(_))
        ));
        assert!(find_items(&[file]).is_ok());
    }

    #[test]
    fn paths_past_windows_limit_are_refused_up_front() {
        let long = PathBuf::from(format!(r"C:\{}\x.txt", "a".repeat(260)));
        assert!(matches!(find_items(&[long]), Err(DragError::TooLong)));
    }
}
