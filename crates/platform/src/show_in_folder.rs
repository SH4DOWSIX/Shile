//! "Show in folder" from other apps while folders open with Shile (Phase 7 task 2): finding out
//! which item they want selected.
//!
//! Windows does this (`SHOpenFolderAndSelectItems`) inside the asking app: it opens the folder,
//! waits up to 20 seconds for a window showing it to appear on Windows' list of folder windows, then
//! asks that window to select the item. Without one, the app just waits, and can look frozen. So a
//! Shile that Windows started for a folder is on that list for a moment ([`wanted_item`]), hears
//! which item it is, and takes itself off again. Nothing tells beforehand whether an app is waiting:
//! the folder is opened first, and this comes after.
//!
//! Only names are passed here; nothing is opened, run or changed. Every other question the asking
//! app could have for a folder window is answered with "not here".

mod stand_in;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Shell::{
    ILGetSize, IShellWindows, IWebBrowserApp, SWC_BROWSER, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, WINDOW_EX_STYLE,
    WINDOW_STYLE,
};
use windows::core::{Error, Result, w};

use crate::drag_source::ItemIds;
use crate::shell_open::com;
use stand_in::StandIn;

/// How long to stay on the list: an app that waits answers in a fraction of a second.
const PATIENCE: Duration = Duration::from_secs(2);
/// The longest wait at once: an app's question can arrive without ending the wait.
const SLICE_MS: u32 = 10;

/// The item another app wants shown in `folder`, which Windows started this Shile for. **Blocks**
/// for [`PATIENCE`] if there's none: call on a thread that shows nothing.
pub fn wanted_item(folder: &Path) -> Option<PathBuf> {
    com();
    match ask(folder) {
        Ok(name) => name.map(|name| folder.join(name)),
        Err(e) => {
            log::debug!("couldn't find out which item to show: {e}");
            None
        }
    }
}

fn ask(folder: &Path) -> Result<Option<String>> {
    // SAFETY: standard COM creation on a COM-initialised thread.
    let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }?;
    let ids = ItemIds::parse(&[folder.to_path_buf()]).map_err(|why| Error::new(E_FAIL, why))?;
    let Some(&folder_id) = ids.pointers().first() else {
        return Ok(None);
    };
    // SAFETY: the id is Windows' own and lives as long as `ids`; its bytes are copied.
    let place = unsafe { InitVariantFromBuffer(folder_id.cast(), ILGetSize(Some(folder_id))) }?;
    let name = Rc::new(RefCell::new(None));
    let hidden = Hidden::new()?;
    let stand_in: IWebBrowserApp = StandIn {
        folder: ids,
        hidden: hidden.0,
        name: name.clone(),
    }
    .into();
    let _listed = Listed::report(&windows, &stand_in, &hidden, &place)?;
    let until = Instant::now() + PATIENCE;
    while name.borrow().is_none() && Instant::now() < until {
        pump();
    }
    let found = name.borrow_mut().take();
    Ok(found)
}

/// A hidden window: Windows' list wants one for each entry.
struct Hidden(HWND);

impl Hidden {
    fn new() -> Result<Self> {
        // SAFETY: a plain window, never shown, of a class Windows always has.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }
        .map(Self)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: the window is this one's own, destroyed once, on the thread that made it.
        if let Err(e) = unsafe { DestroyWindow(self.0) } {
            log::debug!("couldn't destroy a hidden window: {e}");
        }
    }
}

/// An entry on Windows' list of folder windows, taken off it again when dropped.
struct Listed<'a> {
    windows: &'a IShellWindows,
    cookie: i32,
}

impl<'a> Listed<'a> {
    fn report(
        windows: &'a IShellWindows,
        stand_in: &IWebBrowserApp,
        hidden: &Hidden,
        place: &VARIANT,
    ) -> Result<Self> {
        // Window and thread numbers fit in 32 bits, as Windows promises.
        let number = hidden.0.0 as isize as i32;
        // SAFETY: the object and the places live through the calls. The entry is first announced
        // with its place, so it's never on the list without one.
        unsafe {
            let thread = GetCurrentThreadId().cast_signed();
            let cookie =
                windows.RegisterPending(thread, place, &VARIANT::default(), SWC_BROWSER)?;
            let mut listed = Self { windows, cookie };
            listed.cookie = windows.Register(stand_in, number, SWC_BROWSER)?;
            windows.OnNavigate(listed.cookie, place)?;
            Ok(listed)
        }
    }
}

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        // SAFETY: the entry is this one's own, given up once.
        if let Err(e) = unsafe { self.windows.Revoke(self.cookie) } {
            log::debug!("couldn't leave Windows' list of folder windows: {e}");
        }
    }
}

/// Lets the calls from the other app in (they arrive as messages), waiting a moment for one.
fn pump() {
    let mut message = MSG::default();
    // SAFETY: waits on no handles, then handles this thread's own messages.
    unsafe {
        MsgWaitForMultipleObjectsEx(None, SLICE_MS, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::IServiceProvider;
    use windows::Win32::UI::Shell::{ILFindLastID, IShellView, SVSI_SELECT, SWFO_NEEDDISPATCH};
    use windows::core::{GUID, Interface as _};

    /// What Windows asks a folder window for (`SID_SFolderView`).
    const VIEW: GUID = GUID::from_u128(0xcde725b0_ccc9_4519_917e_325d72fab4ce);

    /// Asks for `item` to be selected in `folder`, as Windows does inside another app.
    fn ask_as_windows_does(folder: &Path, item: &Path) -> Result<()> {
        com();
        let ids = ItemIds::parse(&[folder.to_path_buf(), item.to_path_buf()])
            .map_err(|why| Error::new(E_FAIL, why))?;
        let (folder, item) = (ids.pointers()[0], ids.pointers()[1]);
        // SAFETY: Windows' own list and ids, all alive through the calls.
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let place = InitVariantFromBuffer(folder.cast(), ILGetSize(Some(folder)))?;
            let until = Instant::now() + PATIENCE;
            loop {
                let mut number = 0;
                let found = windows.FindWindowSW(
                    &place,
                    &VARIANT::default(),
                    SWC_BROWSER,
                    &raw mut number,
                    SWFO_NEEDDISPATCH,
                );
                match found {
                    Ok(window) => {
                        let document = window.cast::<IWebBrowserApp>()?.Document()?;
                        let view: IShellView =
                            document.cast::<IServiceProvider>()?.QueryService(&VIEW)?;
                        return view.SelectItem(ILFindLastID(item), SVSI_SELECT.0.cast_unsigned());
                    }
                    Err(e) if Instant::now() > until => return Err(e),
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        }
    }

    #[test]
    #[ignore = "is on Windows' real list of folder windows for a moment"]
    fn the_item_another_app_asks_for_is_heard() {
        let dir = tempfile::tempdir().expect("a temp folder");
        // Not a shortened name (RUNNER~1), so both sides mean the same place.
        let folder = std::path::absolute(dir.path()).expect("a full path");
        for name in ["100% \u{444}.txt", "a folder"] {
            let item = folder.join(name);
            std::fs::create_dir(&item).expect("an item");
            let asking = std::thread::spawn({
                let (folder, item) = (folder.clone(), item.clone());
                move || ask_as_windows_does(&folder, &item).map_err(|e| e.to_string())
            });
            let heard = wanted_item(&folder);
            assert_eq!(asking.join().expect("no panic"), Ok(()));
            assert_eq!(heard, Some(item));
        }
        // Nobody asks: it gives up by itself.
        let started = Instant::now();
        assert_eq!(wanted_item(&folder), None);
        assert!(started.elapsed() < PATIENCE * 2);
    }
}
