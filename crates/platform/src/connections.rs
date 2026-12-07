//! Connections to shared folders (Phase 7 task 5): network drives Windows remembers but hasn't
//! connected, and signing in where a user name and password are needed.
//!
//! - [`remembered`]: the drive letters the user gave to shared folders ("Map network drive").
//!   After a start without the network, Windows keeps such a letter in its list only, so programs
//!   don't see the drive. Reads the user's profile; nothing goes over the network.
//! - [`connect_if_needed`]: connects such a drive when a folder on it is opened.
//! - [`sign_in`]: **Windows' own sign-in window**. Shile never sees, keeps or passes on the name
//!   and password; "Remember my credentials" there is Windows' own too.
//!
//! Nothing here changes what Windows remembers: a drive the user mapped stays mapped as it was.
//! Connecting uses the network, so it only happens for a folder the user opened (safety rule S7),
//! and it **may be slow**: never call it on the UI thread.

use std::path::Path;

use shile_core::FsError;
use shile_core::navigation::{Location, Root};
use windows::Win32::Foundation::{HANDLE, HWND, NO_ERROR, WIN32_ERROR};
use windows::Win32::NetworkManagement::WNet::{
    CONNECT_INTERACTIVE, CONNECT_PROMPT, CONNECT_TEMPORARY, NET_CONNECT_FLAGS, NETRESOURCEW,
    RESOURCE_REMEMBERED, RESOURCETYPE_ANY, RESOURCETYPE_DISK, WNET_OPEN_ENUM_USAGE,
    WNetAddConnection3W, WNetCloseEnum, WNetEnumResourceW, WNetGetConnectionW, WNetOpenEnumW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::window_frame::WindowId;
use crate::{drives, errors};

/// `ERROR_ALREADY_ASSIGNED`: the drive letter is connected already.
const ALREADY_ASSIGNED: WIN32_ERROR = WIN32_ERROR(85);
/// `ERROR_MORE_DATA`: the buffer is too small for the next item.
const MORE_DATA: WIN32_ERROR = WIN32_ERROR(234);
/// `ERROR_CONNECTION_UNAVAIL`: remembered, not connected (the share's name is still given).
const CONNECTION_UNAVAIL: WIN32_ERROR = WIN32_ERROR(1201);
/// `ERROR_SESSION_CREDENTIAL_CONFLICT`: Windows allows one account per computer at a time.
const CREDENTIAL_CONFLICT: WIN32_ERROR = WIN32_ERROR(1219);

/// The room first given for a list of connections; grown when one doesn't fit.
const LIST_BYTES: usize = 16 * 1024;
/// Give up growing here (no list is this long).
const LIST_BYTES_MAX: usize = 1024 * 1024;

/// The drive letters Windows remembers for shared folders, connected or not, with the shared
/// folder each leads to (`\\nas\media`).
pub fn remembered() -> Vec<(char, String)> {
    let mut list = HANDLE::default();
    // SAFETY: asks for the remembered connections; no starting resource, and the handle goes into
    // a local that `Listing` closes.
    let opened = unsafe {
        WNetOpenEnumW(
            RESOURCE_REMEMBERED,
            RESOURCETYPE_DISK,
            WNET_OPEN_ENUM_USAGE(0),
            None,
            &mut list,
        )
    };
    if opened != NO_ERROR {
        log::debug!("no list of remembered network drives: {opened:?}");
        return Vec::new();
    }
    let list = Listing(list);
    let mut found = Vec::new();
    let mut bytes = LIST_BYTES;
    loop {
        // `u64`s, so the records Windows writes at the start are aligned.
        let mut buffer = vec![0u64; bytes / 8];
        let mut count = u32::MAX;
        let mut size = bytes as u32;
        // SAFETY: the list is open; `buffer` is writable and `size` says how big it is.
        let read =
            unsafe { WNetEnumResourceW(list.0, &mut count, buffer.as_mut_ptr().cast(), &mut size) };
        if read == MORE_DATA && bytes < LIST_BYTES_MAX {
            bytes *= 4;
            continue;
        }
        if read != NO_ERROR || count == 0 {
            // The normal end of the list, or no more to be had.
            return found;
        }
        // SAFETY: on success the buffer starts with `count` records, aligned as above; it lives
        // until the end of this turn.
        let records = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<NETRESOURCEW>(), count as usize)
        };
        found.extend(records.iter().filter_map(|record| {
            let letter = drive_letter(&text(record.lpLocalName)?)?;
            Some((letter, text(record.lpRemoteName)?))
        }));
    }
}

/// The open list of connections; closed when dropped.
struct Listing(HANDLE);

impl Drop for Listing {
    fn drop(&mut self) {
        // SAFETY: the handle came from `WNetOpenEnumW` and is closed exactly once, here.
        let closed = unsafe { WNetCloseEnum(self.0) };
        if closed != NO_ERROR {
            log::debug!("couldn't close the list of network drives: {closed:?}");
        }
    }
}

/// A string inside a record (`None` if it's missing or unreadable).
fn text(from: PWSTR) -> Option<String> {
    if from.is_null() {
        return None;
    }
    // SAFETY: Windows' records hold null-terminated strings inside the same buffer.
    unsafe { from.to_string() }.ok()
}

/// The letter in a device name (`Z:`); other devices (printers) have none.
fn drive_letter(device: &str) -> Option<char> {
    let mut chars = device.chars();
    match (chars.next(), chars.next(), chars.next()) {
        (Some(letter), Some(':'), None) if letter.is_ascii_alphabetic() => {
            Some(letter.to_ascii_uppercase())
        }
        _ => None,
    }
}

/// The shared folder a network drive leads to (`\\nas\media`). Asks Windows' own list, not the
/// network.
pub fn share_of(letter: char) -> Option<String> {
    let device = wide(&format!("{letter}:"));
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: `device` is null-terminated; `name` is writable and `length` says how long it is.
    let answer = unsafe {
        WNetGetConnectionW(
            PCWSTR(device.as_ptr()),
            Some(PWSTR(name.as_mut_ptr())),
            &mut length,
        )
    };
    if answer != NO_ERROR && answer != CONNECTION_UNAVAIL {
        return None;
    }
    let end = name.iter().position(|&c| c == 0)?;
    let share = String::from_utf16_lossy(name.get(..end)?);
    share.starts_with(r"\\").then_some(share)
}

/// If `folder` is on a network drive Windows remembers but hasn't connected, connects it (with
/// the account Windows would use by itself; never asks anything). Everything else is left alone,
/// in no time: only a letter that isn't in use is looked up.
pub fn connect_if_needed(folder: &Path) -> Result<(), FsError> {
    let Some(letter) = letter_of(folder) else {
        return Ok(());
    };
    if drives::in_use(letter) {
        return Ok(());
    }
    let Some((_, share)) = remembered().into_iter().find(|(l, _)| *l == letter) else {
        return Ok(());
    };
    log::debug!("connecting {letter}: again");
    let device = Some(format!("{letter}:"));
    match connect(device, &share, None, NET_CONNECT_FLAGS(0)) {
        // Another tab was quicker.
        NO_ERROR | ALREADY_ASSIGNED => Ok(()),
        error => Err(errors::from_win32(error.0)),
    }
}

/// The drive letter a full path starts with.
fn letter_of(path: &Path) -> Option<char> {
    let mut chars = path.to_str()?.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    (chars.next() == Some(':')).then(|| letter.to_ascii_uppercase())
}

/// Why signing in didn't work.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SignInError {
    /// The user closed Windows' window.
    #[error("cancelled")]
    Cancelled,
    /// This PC is signed in to that computer with another account, and Windows allows only one.
    #[error("another account is in use")]
    OtherAccount,
    /// Anything else.
    #[error("{0}")]
    Failed(FsError),
}

/// Shows Windows' sign-in window for the computer `folder` is on, over `owner`, and connects.
/// **Waits for the user**: call on a thread of its own.
pub fn sign_in(folder: &Location, owner: Option<WindowId>) -> Result<(), SignInError> {
    let (device, share) = match folder.root() {
        Root::Server(server) => (None, format!(r"\\{server}\IPC$")),
        Root::Share { server, share } => (None, format!(r"\\{server}\{share}")),
        Root::Drive(letter) => {
            let share = share_of(*letter).ok_or(SignInError::Failed(FsError::NotFound))?;
            // A letter in use stays as it is: the shared folder behind it is signed in to.
            let device = (!drives::in_use(*letter)).then(|| format!("{letter}:"));
            (device, share)
        }
    };
    // Without a letter, the connection is for now only. (With one, Windows already remembers it.)
    let lasting = if device.is_some() {
        NET_CONNECT_FLAGS(0)
    } else {
        CONNECT_TEMPORARY
    };
    let flags = CONNECT_INTERACTIVE | CONNECT_PROMPT | lasting;
    match connect(device, &share, owner, flags) {
        NO_ERROR | ALREADY_ASSIGNED => Ok(()),
        CREDENTIAL_CONFLICT => Err(SignInError::OtherAccount),
        error => Err(match errors::from_win32(error.0) {
            FsError::Cancelled => SignInError::Cancelled,
            other => SignInError::Failed(other),
        }),
    }
}

/// Connects to `share` (as drive `device`, if given). No name or password is ever passed: Windows
/// uses the ones it has, or asks for them itself when `flags` say so.
fn connect(
    device: Option<String>,
    share: &str,
    owner: Option<WindowId>,
    flags: NET_CONNECT_FLAGS,
) -> WIN32_ERROR {
    let mut device = device.map(|device| wide(&device));
    let mut remote = wide(share);
    let resource = NETRESOURCEW {
        dwType: if share.ends_with(r"\IPC$") {
            RESOURCETYPE_ANY
        } else {
            RESOURCETYPE_DISK
        },
        lpLocalName: device
            .as_mut()
            .map_or(PWSTR::null(), |device| PWSTR(device.as_mut_ptr())),
        lpRemoteName: PWSTR(remote.as_mut_ptr()),
        ..Default::default()
    };
    let owner = owner.map(|WindowId(window)| HWND(window as *mut _));
    // SAFETY: `resource` and the null-terminated strings it points at outlive the call; the owner
    // is one of Shile's windows (a closed one is only refused).
    unsafe { WNetAddConnection3W(owner, &resource, PCWSTR::null(), PCWSTR::null(), flags) }
}

/// `text`, null-terminated.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drive_letters_count_as_drives() {
        assert_eq!(drive_letter("Z:"), Some('Z'));
        assert_eq!(drive_letter("y:"), Some('Y'));
        assert_eq!(drive_letter("LPT1"), None);
        assert_eq!(drive_letter("LPT1:"), None);
        assert_eq!(drive_letter(""), None);
    }

    #[test]
    fn a_path_names_its_drive() {
        assert_eq!(letter_of(Path::new(r"z:\films\2024")), Some('Z'));
        assert_eq!(letter_of(Path::new(r"C:\")), Some('C'));
        assert_eq!(letter_of(Path::new(r"\\nas\media")), None);
        assert_eq!(letter_of(Path::new("")), None);
    }

    #[test]
    fn ordinary_folders_need_no_connecting() {
        assert_eq!(connect_if_needed(&std::env::temp_dir()), Ok(()));
        assert_eq!(connect_if_needed(Path::new(r"\\nas\media")), Ok(()));
    }

    #[test]
    fn remembered_drives_lead_to_shared_folders() {
        // Whatever this PC remembers.
        for (letter, share) in remembered() {
            assert!(letter.is_ascii_uppercase(), "{letter}");
            assert!(share.starts_with(r"\\"), "{share}");
        }
    }

    #[test]
    fn a_local_drive_has_no_shared_folder() {
        assert_eq!(share_of('C'), None);
    }
}
