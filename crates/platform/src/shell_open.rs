//! Opening files the way Explorer does: with the program Windows associates with them, and reading
//! where shortcuts (`.lnk`) point so folder shortcuts can open inside Shile.
//!
//! Both can take a while (a program starting, a security prompt, a network path), so callers run
//! them on a background thread. Safety rule S5: these are only ever called for an item the user
//! explicitly opened.

use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_NO_ASSOCIATION, HWND};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
    STGM_READ,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
    ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Interface as _, PCWSTR, w};

use crate::errors::win32_code;
use crate::window_frame::WindowId;

/// Why a file didn't open, in Windows' own words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct OpenError(pub String);

/// Opens `path` with its associated program (its default "open" action). A file type with no
/// program gets Windows' "How do you want to open this file?" choice instead. `owner` is the window
/// any Windows prompt should belong to. **Blocks** until Windows has started it: call off the UI
/// thread.
pub fn open(path: &Path, owner: Option<WindowId>) -> Result<(), OpenError> {
    com();
    match execute(path, None, owner) {
        Err(e) if win32_code(&e) == Some(ERROR_NO_ASSOCIATION.0) => {
            execute(path, Some(w!("openas")), owner).map_err(to_open_error)
        }
        other => other.map_err(to_open_error),
    }
}

/// Opens `folder` in File Explorer, also while folders open with Shile (Phase 7 task 2): Windows'
/// "explore" is only ever Explorer's. **Blocks** as [`open`] does.
pub fn open_in_explorer(folder: &Path, owner: Option<WindowId>) -> Result<(), OpenError> {
    com();
    execute(folder, Some(w!("explore")), owner).map_err(to_open_error)
}

fn to_open_error(e: windows::core::Error) -> OpenError {
    OpenError(e.message().trim().trim_end_matches('.').to_owned())
}

fn execute(
    path: &Path,
    verb: Option<PCWSTR>,
    owner: Option<WindowId>,
) -> windows::core::Result<()> {
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Wait until the program has been started (this thread may end soon after), and report
        // errors to us instead of showing Windows' own error boxes: Shile explains them itself.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner.map_or_else(HWND::default, |w| HWND(w.0 as *mut core::ffi::c_void)),
        lpVerb: verb.unwrap_or(PCWSTR::null()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` is fully initialised with its size set; every string it points to (`file`,
    // the verb) lives until the call returns, and the call doesn't keep them.
    unsafe { ShellExecuteExW(&mut info) }
}

/// Where the shortcut at `path` points, without trying to repair broken ones (no searching, no
/// prompts). `None` if it isn't a readable shortcut or points nowhere on disk (a shortcut to a
/// web page or a Control Panel item). **May be slow** (a target on a network): call off the UI
/// thread.
pub fn shortcut_target(path: &Path) -> Option<PathBuf> {
    shortcut_details(path).map(|(target, _)| target)
}

/// Where the shortcut at `path` points and whether that was a folder, both as the shortcut itself
/// recorded them: nothing at the target is read, so a target on a sleeping server costs nothing.
/// `None` as for [`shortcut_target`]. Call off the UI thread (it reads the shortcut file).
pub fn shortcut_details(path: &Path) -> Option<(PathBuf, bool)> {
    stored_target(&load_shortcut(path)?)
}

/// What the shortcut at `path` starts, and with which arguments. Otherwise as [`shortcut_details`].
pub(crate) fn shortcut_command(path: &Path) -> Option<(PathBuf, String)> {
    let link = load_shortcut(path)?;
    let (target, _) = stored_target(&link)?;
    let mut arguments = [0u16; 1024];
    // SAFETY: `arguments` is a writable buffer whose length the binding passes.
    unsafe { link.GetArguments(&mut arguments) }.ok()?;
    let len = arguments.iter().position(|&c| c == 0)?;
    Some((target, String::from_utf16_lossy(&arguments[..len])))
}

fn load_shortcut(path: &Path) -> Option<IShellLinkW> {
    com();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: standard COM creation of the system shortcut object on a COM-initialised thread.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    // SAFETY: `file` is a null-terminated path that outlives the call; read-only access.
    unsafe { persist.Load(PCWSTR(file.as_ptr()), STGM_READ) }.ok()?;
    Some(link)
}

/// Where `link` points and whether that was a folder, as it recorded them.
fn stored_target(link: &IShellLinkW) -> Option<(PathBuf, bool)> {
    let mut target = [0u16; 32_768];
    let mut find = WIN32_FIND_DATAW::default();
    // SAFETY: `target` is a writable buffer whose length the binding passes; flag 0 asks for the
    // stored path as is (no resolving, so no disk search or UI).
    unsafe { link.GetPath(&mut target, &mut find, 0) }.ok()?;
    let len = target.iter().position(|&c| c == 0).unwrap_or(0);
    let is_folder = find.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    (len > 0).then(|| {
        (
            PathBuf::from(String::from_utf16_lossy(&target[..len])),
            is_folder,
        )
    })
}

/// Shell calls need COM on the calling thread. Repeated calls are harmless.
pub(crate) fn com() {
    // SAFETY: initialising COM on the current thread; an "already initialised" answer is fine.
    let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if result.is_err() {
        log::debug!("COM was already set up differently on this thread: {result:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::IShellLinkW;

    /// Makes a shortcut at `link` pointing to `target`.
    fn make_shortcut(link: &Path, target: &Path) {
        com();
        let target_w: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
        let link_w: Vec<u16> = link.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: test-only COM calls with null-terminated strings that outlive each call.
        unsafe {
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("shell link");
            shell_link
                .SetPath(PCWSTR(target_w.as_ptr()))
                .expect("set path");
            let persist: IPersistFile = shell_link.cast().expect("persist");
            persist.Save(PCWSTR(link_w.as_ptr()), true).expect("save");
        }
    }

    #[test]
    fn shortcuts_to_folders_and_files_are_read() {
        let dir = tempfile::tempdir().expect("temp");
        let folder = dir.path().join("Target folder");
        std::fs::create_dir(&folder).expect("mkdir");
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "x").expect("write");

        make_shortcut(&dir.path().join("to folder.lnk"), &folder);
        make_shortcut(&dir.path().join("to file.lnk"), &file);

        assert_eq!(
            shortcut_target(&dir.path().join("to folder.lnk")),
            Some(folder.clone())
        );
        assert_eq!(
            shortcut_target(&dir.path().join("to file.lnk")),
            Some(file.clone())
        );
        assert_eq!(
            shortcut_details(&dir.path().join("to folder.lnk")),
            Some((folder, true))
        );
        assert_eq!(
            shortcut_details(&dir.path().join("to file.lnk")),
            Some((file, false))
        );
    }

    #[test]
    fn non_shortcuts_have_no_target() {
        let dir = tempfile::tempdir().expect("temp");
        let fake = dir.path().join("fake.lnk");
        std::fs::write(&fake, "not a shortcut").expect("write");
        assert_eq!(shortcut_target(&fake), None);
        assert_eq!(shortcut_target(&dir.path().join("missing.lnk")), None);
    }

    #[test]
    fn opening_a_missing_file_reports_an_error_without_running_anything() {
        let dir = tempfile::tempdir().expect("temp");
        let missing = dir.path().join("does not exist.txt");
        let err = open(&missing, None).expect_err("must fail");
        assert!(!err.0.is_empty());
    }
}
