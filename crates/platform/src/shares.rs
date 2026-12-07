//! The shared folders of a computer on the network (`\\server`), so opening a computer shows its
//! shares as folders, as Explorer does. Read with `NetShareEnum`.
//!
//! Only ordinary folder shares are listed: printers, Windows' own admin shares (`C$`, `ADMIN$`,
//! `IPC$`) and shares hidden with a trailing `$` are left out, as in Explorer. Reading a computer
//! goes across the network and **may be slow**: the loader calls it on a worker thread like any
//! other listing.

use std::path::Path;

use shile_core::{Entry, FsError};
use windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows::Win32::Storage::FileSystem::{
    NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_SPECIAL,
};
use windows::core::PCWSTR;

use crate::errors;

/// "Send everything at once" for `NetShareEnum`'s preferred size.
const MAX_PREFERRED_LENGTH: u32 = u32::MAX;

/// The low bits of a share's type say what it shares (folder, printer, device, IPC).
const SHARE_KIND_MASK: u32 = 0xFF;

/// If `dir` is a bare computer (`\\server`, no share after it), its name.
pub fn server_only(dir: &Path) -> Option<&str> {
    let text = dir.to_str()?;
    let rest = text.strip_prefix(r"\\")?;
    // `\\?\…` and `\\.\…` are local device paths, not computers.
    if rest.starts_with(['?', '.']) {
        return None;
    }
    let name = rest.trim_end_matches('\\');
    (!name.is_empty() && !name.contains('\\')).then_some(name)
}

/// The folder shares of `server`, as folder entries (no sizes or dates: shares don't have them).
pub fn list(server: &str) -> Result<Vec<Entry>, FsError> {
    let address: Vec<u16> = format!(r"\\{server}").encode_utf16().chain([0]).collect();
    let mut buffer: *mut u8 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: `address` is a null-terminated string that outlives the call; the out-pointers
    // point at locals. On success Windows allocates `buffer`, which `NetBuffer` frees below.
    let status = unsafe {
        NetShareEnum(
            PCWSTR(address.as_ptr()),
            1,
            &mut buffer,
            MAX_PREFERRED_LENGTH,
            &mut read,
            &mut total,
            None,
        )
    };
    let buffer = NetBuffer(buffer);
    if status != 0 {
        return Err(errors::from_win32(status));
    }
    if buffer.0.is_null() || read == 0 {
        return Ok(Vec::new());
    }
    // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records (level 1 was asked for),
    // and it stays alive until `buffer` drops at the end of this function.
    let infos =
        unsafe { std::slice::from_raw_parts(buffer.0.cast::<SHARE_INFO_1>(), read as usize) };
    let mut shares = Vec::with_capacity(infos.len());
    for info in infos {
        // SAFETY: each record's name is a valid null-terminated string inside the buffer.
        let Ok(name) = (unsafe { info.shi1_netname.to_string() }) else {
            continue;
        };
        if is_folder_share(&name, info.shi1_type.0) {
            shares.push(Entry::dir(name));
        }
    }
    Ok(shares)
}

/// Whether a share is an ordinary shared folder that Explorer would show.
fn is_folder_share(name: &str, kind: u32) -> bool {
    kind & SHARE_KIND_MASK == STYPE_DISKTREE.0
        && kind & STYPE_SPECIAL.0 == 0
        && !name.is_empty()
        && !name.ends_with('$')
}

/// A buffer Windows' network calls allocated; freed when dropped.
struct NetBuffer(*mut u8);

impl Drop for NetBuffer {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: the pointer came from `NetShareEnum` and is freed exactly once, here.
        let status = unsafe { NetApiBufferFree(Some(self.0.cast_const().cast())) };
        if status != 0 {
            log::debug!("couldn't free a network buffer: {status}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::{STYPE_IPC, STYPE_PRINTQ};

    #[test]
    fn bare_computers_are_recognised() {
        assert_eq!(server_only(Path::new(r"\\NAS")), Some("NAS"));
        assert_eq!(server_only(Path::new(r"\\NAS\")), Some("NAS"));
        assert_eq!(server_only(Path::new(r"\\NAS\media")), None);
        assert_eq!(server_only(Path::new(r"\\?\C:\x")), None);
        assert_eq!(server_only(Path::new(r"\\.\pipe")), None);
        assert_eq!(server_only(Path::new(r"\\")), None);
        assert_eq!(server_only(Path::new(r"C:\Users")), None);
    }

    #[test]
    fn only_ordinary_folder_shares_show() {
        assert!(is_folder_share("Media", STYPE_DISKTREE.0));
        assert!(!is_folder_share("C$", STYPE_DISKTREE.0 | STYPE_SPECIAL.0));
        assert!(!is_folder_share(
            "ADMIN$",
            STYPE_DISKTREE.0 | STYPE_SPECIAL.0
        ));
        assert!(!is_folder_share("IPC$", STYPE_IPC.0 | STYPE_SPECIAL.0));
        assert!(!is_folder_share("Secret$", STYPE_DISKTREE.0));
        assert!(!is_folder_share("Printer", STYPE_PRINTQ.0));
    }

    #[test]
    fn this_computer_can_be_read_without_admin_shares() {
        // The Server service may be off, in which case there's simply an error to report.
        let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into());
        if let Ok(shares) = list(&host) {
            assert!(shares.iter().all(|s| s.is_dir() && !s.name.ends_with('$')));
        }
    }
}
