//! What the uninstaller has Shile do first (Phase 7 task 6): `shile.exe --before-uninstall` takes
//! back what Shile put into Windows, shows nothing, and ends.
//!
//! - Folders open with File Explorer again, if they opened with this Shile. If that fails the
//!   process says so (its exit code), and the uninstaller stops: without Shile, folders couldn't be
//!   opened by double-click.
//! - The taskbar button's menu, which Windows keeps, is removed, and so is the shortcut that starts
//!   this Shile with Windows.
//!
//! The program, its shortcut and (only if the user says so) Shile's data are removed by the
//! uninstaller itself: `installer/shile.iss`.

use crate::{replace_explorer, start_with_windows};

/// Does it. Returns the process's exit code: 0 if Shile can be removed.
pub fn prepare() -> i32 {
    if let Err(why) = shile_platform::jump_list::remove() {
        log::warn!("couldn't remove the taskbar button's menu: {why}");
    }
    if let Err(why) = start_with_windows::take_back() {
        log::warn!("couldn't remove the shortcut that starts Shile with Windows: {why}");
    }
    match replace_explorer::give_back() {
        Ok(()) => 0,
        Err(why) => {
            log::error!("couldn't put back what opens folders: {why}");
            1
        }
    }
}
