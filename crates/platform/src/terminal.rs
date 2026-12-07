//! Opening a terminal in a folder (the right-click menu's "Open in Terminal", Phase 3 task 10b).
//!
//! Windows Terminal if it's installed (`wt.exe`), else PowerShell in its own window. The folder is
//! given as the program's starting folder, never written into a command line, so no name can be
//! misread (Windows Terminal treats `;` in its arguments as "and then run").
//!
//! Starting a program can take a moment: call this off the UI thread.

use std::io::ErrorKind;
use std::os::windows::process::CommandExt as _;
use std::path::Path;
use std::process::Command;

use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;

/// Opens a terminal in `folder`. Errors are said as a sentence ending without a full stop.
pub fn open_in(folder: &Path) -> Result<(), String> {
    match Command::new("wt.exe")
        .args(["-d", "."])
        .current_dir(folder)
        .spawn()
    {
        Ok(_terminal) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound && folder.is_dir() => {
            log::info!("Windows Terminal isn't installed; opening PowerShell");
        }
        Err(e) => return Err(why(&e, folder)),
    }
    Command::new("powershell.exe")
        .arg("-NoExit")
        .current_dir(folder)
        .creation_flags(CREATE_NEW_CONSOLE.0)
        .spawn()
        .map(|_shell| ())
        .map_err(|e| why(&e, folder))
}

/// Why the terminal couldn't start, in plain words.
fn why(e: &std::io::Error, folder: &Path) -> String {
    log::warn!("couldn't open a terminal in {}: {e}", folder.display());
    if !folder.is_dir() {
        "the folder can't be reached".to_owned()
    } else if folder.as_os_str().len() >= 248 {
        // Windows won't start a program in a folder with a path this long.
        "the folder's path is too long for a terminal to start in".to_owned()
    } else {
        format!("Windows said: {e}")
    }
}
