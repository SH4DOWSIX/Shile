//! Drops that Shile passes to **Windows' own drop handler** for the folder dropped on, the one
//! Explorer uses (Phase 3 task 9d, agreed with the owner: docs/PLAN.md §10). Ordinary drops of
//! plain files keep Shile's own handling (its questions, cards and Ctrl+Z,
//! [`crate::drop_target`]); the awkward kinds go to Windows, so every program that works with
//! Explorer works with Shile:
//!
//! - **Handed-over items** ([`shile_core::drop_effect::handed_over`]): every file sits in
//!   Windows' temporary folder and the source didn't describe them as shell items. FileZilla
//!   hands over an empty placeholder folder its add-on watches being copied, during the drop, to
//!   learn where to download; 7-Zip hands over files it unpacked and deletes once the drag ends.
//! - **No plain file list**, but shell items (Control Panel entries, phones) or virtual files
//!   (Outlook attachments, pictures from a browser, a zip folder's insides).
//!
//! Windows then shows its own progress window, "replace?" box and (for a right-button drop) its
//! own menu, and Shile's Ctrl+Z doesn't cover what it did.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use shile_core::drop_effect;
use windows::Win32::Foundation::{POINTL, S_OK};
use windows::Win32::Storage::FileSystem::{GetLongPathNameW, GetShortPathNameW, GetTempPathW};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_NONE, IDropTarget};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CFSTR_FILEDESCRIPTORA, CFSTR_FILEDESCRIPTORW, CFSTR_SHELLIDLIST, IShellItem,
    SHCreateItemFromParsingName,
};
use windows::core::{HSTRING, PCWSTR};

use crate::drop_target::{Carried, format_of};

/// What a drag carries, from its file list (`files`, if it has one) and the other kinds of data
/// it offers. `None`: nothing a folder can take (text from a web page, say).
pub(crate) fn carried(data: &IDataObject, files: Option<Vec<PathBuf>>) -> Option<Carried> {
    let shell_items = offers(data, CFSTR_SHELLIDLIST);
    match files {
        Some(files) if drop_effect::handed_over(&files, temp_folders(), shell_items) => {
            Some(Carried::ForWindows(files))
        }
        Some(files) => Some(Carried::Files(files)),
        None if shell_items
            || offers(data, CFSTR_FILEDESCRIPTORW)
            || offers(data, CFSTR_FILEDESCRIPTORA) =>
        {
            Some(Carried::ForWindows(Vec::new()))
        }
        None => None,
    }
}

/// Drops `data` into `folder` through the folder's own Windows drop handler, as if it had been
/// dragged there in Explorer: `entered` are the keys and buttons held while dragging (a right
/// button gets Windows' menu), `keys` those at the drop, `at` the point (screen pixels),
/// `allowed` what the source allows. Answers the effect to report to the source, as Explorer
/// would. Runs on the window's thread, inside the drop: Windows may show a menu or a question
/// and wait for it.
pub(crate) fn pass_on(
    data: &IDataObject,
    folder: &Path,
    entered: MODIFIERKEYS_FLAGS,
    keys: MODIFIERKEYS_FLAGS,
    at: POINTL,
    allowed: DROPEFFECT,
) -> DROPEFFECT {
    let target = match folder_target(folder) {
        Ok(target) => target,
        Err(e) => {
            log::warn!("no Windows drop handler for {}: {e}", folder.display());
            return DROPEFFECT_NONE;
        }
    };
    log::debug!(
        "passing a drop to Windows' handler for {} (keys {:#x} then {:#x}, allowed {:#x})",
        folder.display(),
        entered.0,
        keys.0,
        allowed.0
    );
    let mut effect = allowed;
    // SAFETY: a live drop target, data object and effect for each call, in the order Windows
    // calls them itself (enter, then drop; or leave when the folder refuses).
    unsafe {
        if let Err(e) = target.DragEnter(data, entered, at, &raw mut effect) {
            log::warn!("Windows' drop handler refused the drag: {e}");
            return DROPEFFECT_NONE;
        }
        if effect == DROPEFFECT_NONE {
            if let Err(e) = target.DragLeave() {
                log::debug!("Windows' drop handler: {e}");
            }
            return DROPEFFECT_NONE;
        }
        let mut effect = allowed;
        match target.Drop(data, keys, at, &raw mut effect) {
            Ok(()) => {
                log::debug!("Windows' drop handler answered {:#x}", effect.0);
                effect
            }
            Err(e) => {
                log::warn!("Windows' drop handler failed: {e}");
                DROPEFFECT_NONE
            }
        }
    }
}

/// The drop handler Windows has for `folder`.
fn folder_target(folder: &Path) -> windows::core::Result<IDropTarget> {
    // SAFETY: plain shell calls with a path that outlives them.
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(&HSTRING::from(folder.as_os_str()), None)?;
        item.BindToHandler(None, &BHID_SFUIObject)
    }
}

/// Whether `data` offers the registered format `name`.
fn offers(data: &IDataObject, name: PCWSTR) -> bool {
    // SAFETY: a constant format name; a plain query on a live data object.
    unsafe {
        let Ok(format) = u16::try_from(RegisterClipboardFormatW(name)) else {
            return false;
        };
        let format = format_of(format);
        data.QueryGetData(&raw const format) == S_OK
    }
}

/// Windows' temporary folders for this user, each in its long and short (8.3) spelling, since
/// programs hand over paths in either: the user's own (`GetTempPathW`) and Windows' (where
/// programs run as administrator put theirs). Read once.
fn temp_folders() -> &'static [PathBuf] {
    static FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let mut buffer = [0u16; 1024];
        // SAFETY: a buffer for the answer, its length passed with it.
        let len = unsafe { GetTempPathW(Some(&mut buffer)) } as usize;
        let mut roots = Vec::new();
        if (1..buffer.len()).contains(&len) {
            roots.push(PathBuf::from(String::from_utf16_lossy(&buffer[..len])));
        }
        if let Some(windows) = std::env::var_os("SystemRoot") {
            roots.push(Path::new(&windows).join("Temp"));
        }
        let mut all = Vec::new();
        for root in roots {
            for spelling in [Spelling::Long, Spelling::Short] {
                if let Some(other) = respelled(&root, spelling)
                    && !all.contains(&other)
                {
                    all.push(other);
                }
            }
            if !all.contains(&root) {
                all.push(root);
            }
        }
        log::debug!("temporary folders: {all:?}");
        all
    })
}

#[derive(Clone, Copy)]
pub(crate) enum Spelling {
    Long,
    Short,
}

/// `path` spelled out in full or in 8.3 short names, if Windows can.
pub(crate) fn respelled(path: &Path, spelling: Spelling) -> Option<PathBuf> {
    let name = HSTRING::from(path.as_os_str());
    let mut buffer = [0u16; 1024];
    // SAFETY: a path that outlives the call and a buffer with its length.
    let len = unsafe {
        match spelling {
            Spelling::Long => GetLongPathNameW(&name, Some(&mut buffer)),
            Spelling::Short => GetShortPathNameW(&name, Some(&mut buffer)),
        }
    } as usize;
    (1..buffer.len())
        .contains(&len)
        .then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..len])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_temporary_folder_is_known_in_both_spellings() {
        let folders = temp_folders();
        let temp = std::env::temp_dir();
        assert!(
            folders
                .iter()
                .any(|f| shile_core::file_ops::paths::same(f, &temp)),
            "{folders:?} lacks {temp:?}"
        );
        let item = temp.join("fz3-1");
        assert!(drop_effect::handed_over(&[item], folders, false));
    }
}
