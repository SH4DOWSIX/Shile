//! `CF_HDROP`, Windows' "list of files" format, shared by the clipboard ([`crate::clipboard`])
//! and drag and drop ([`crate::drop_target`]): a `DROPFILES` header, then each full path in
//! UTF-16 with a nul after it, then one more nul.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};

/// The `CF_HDROP` bytes for `paths`.
pub(crate) fn encode(paths: &[PathBuf]) -> Vec<u8> {
    let header_size = std::mem::size_of::<DROPFILES>();
    let header = DROPFILES {
        pFiles: u32::try_from(header_size).unwrap_or(u32::MAX),
        pt: POINT { x: 0, y: 0 },
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut wide: Vec<u16> = Vec::new();
    for path in paths {
        wide.extend(Path::new(path).as_os_str().encode_wide());
        wide.push(0);
    }
    wide.push(0);
    // SAFETY: `DROPFILES` is a plain C struct; its bytes are what Windows reads.
    let header_bytes =
        unsafe { std::slice::from_raw_parts((&raw const header).cast::<u8>(), header_size) };
    let mut bytes = header_bytes.to_vec();
    bytes.extend(wide_bytes(&wide));
    bytes
}

/// UTF-16 units as little-endian bytes.
pub(crate) fn wide_bytes(wide: &[u16]) -> Vec<u8> {
    wide.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// The paths in `CF_HDROP` data, exactly (names that aren't valid Unicode included). Windows
/// reads it, so lists from older programs in 8-bit text work too.
///
/// # Safety
/// `drop` must be valid `CF_HDROP` data (locked or owned by the caller) for the whole call.
pub(crate) unsafe fn decode(drop: HDROP) -> Vec<PathBuf> {
    // SAFETY: the caller vouches for `drop`; each buffer is sized from the length Windows
    // reports, plus the nul.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        (0..count)
            .filter_map(|i| {
                let len = DragQueryFileW(drop, i, None);
                if len == 0 {
                    return None;
                }
                let mut buffer = vec![0u16; len as usize + 1];
                let written = DragQueryFileW(drop, i, Some(&mut buffer)) as usize;
                buffer.truncate(written);
                Some(PathBuf::from(OsString::from_wide(&buffer)))
            })
            .collect()
    }
}
