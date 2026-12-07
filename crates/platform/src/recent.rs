//! The files opened recently, from Windows' own Recent list (Phase 2 task 8, the Home page).
//!
//! Windows keeps a shortcut per opened file in the user's Recent folder. This reads those
//! shortcuts (never changing them) and hands them to [`shile_core::recent::pick`], which chooses
//! what to show. Nothing at the files themselves is read, so a file on a sleeping server costs
//! nothing. **Blocks** while reading the folder and the shortcuts: call off the UI thread.

use std::path::Path;

use shile_core::recent::{RecentFile, Shortcut, Target, pick};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::w;

use crate::{known_folders, shell_open};

/// The files opened most recently, newest first (at most [`shile_core::recent::SHOWN`]). Empty if
/// Windows keeps no Recent list (it can be turned off) or it can't be read.
pub fn files() -> Vec<RecentFile> {
    let Some(dir) = known_folders::recent() else {
        log::info!("Windows doesn't say where its Recent list is");
        return Vec::new();
    };
    files_in(&dir)
}

/// Whether Windows keeps its Recent list. The user can switch it off (Settings › Personalization ›
/// Start › "Show recently opened items…"); Windows then empties the list and adds nothing to it.
/// Only **reads** the setting (`Start_TrackDocs` under the current user's Explorer settings;
/// missing means on, as in Windows).
pub fn windows_keeps_list() -> bool {
    let mut value: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the key and value names are static wide strings; `value` and `size` are live locals
    // with `size` giving `value`'s size in bytes, as the call expects for a DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("Start_TrackDocs"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    result != ERROR_SUCCESS || value != 0
}

/// [`files`], from the shortcuts in `dir` (for tests).
pub fn files_in(dir: &Path) -> Vec<RecentFile> {
    let listing = match std::fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(e) => {
            log::info!("couldn't read the Recent list at {}: {e}", dir.display());
            return Vec::new();
        }
    };
    let shortcuts = listing
        .filter_map(Result::ok)
        .filter(|item| {
            item.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|item| {
            let modified = item.metadata().ok()?.modified().ok()?;
            Some(Shortcut {
                path: item.path(),
                modified,
            })
        })
        .collect();
    pick(shortcuts, |path| {
        shell_open::shortcut_details(path).map(|(path, is_folder)| Target { path, is_folder })
    })
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt as _;

    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface as _, PCWSTR};

    use super::*;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain([0]).collect()
    }

    /// Makes a shortcut at `link` pointing to `target`.
    fn make_shortcut(link: &Path, target: &Path) {
        shell_open::com();
        let (target_w, link_w) = (wide(target), wide(link));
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
    fn files_are_read_from_shortcuts_and_folders_left_out() {
        let dir = tempfile::tempdir().expect("temp");
        let recent = dir.path().join("Recent");
        std::fs::create_dir(&recent).expect("mkdir");
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "x").expect("write");
        let folder = dir.path().join("Photos");
        std::fs::create_dir(&folder).expect("mkdir");
        make_shortcut(&recent.join("notes.txt.lnk"), &file);
        make_shortcut(&recent.join("Photos.lnk"), &folder);
        std::fs::write(recent.join("not a shortcut.txt"), "x").expect("write");

        let files = files_in(&recent);
        assert_eq!(files.len(), 1, "{files:?}");
        assert_eq!(files[0].path, file);
    }

    #[test]
    fn a_missing_recent_folder_gives_nothing() {
        let dir = tempfile::tempdir().expect("temp");
        assert!(files_in(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn windows_own_switch_can_be_read() {
        // On or off depends on this PC; just check it reads without trouble.
        let _ = windows_keeps_list();
    }

    #[test]
    fn the_real_recent_list_can_be_read() {
        // Whatever this PC has opened lately; just check it reads without trouble.
        let files = files();
        assert!(files.len() <= shile_core::recent::SHOWN);
    }
}
