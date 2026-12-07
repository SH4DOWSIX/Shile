//! Asks Windows for one file's thumbnail. **Runs only in the thumbnail helper** (S8): Windows
//! answers with other programs' add-ons, loaded into the process that asks.
//!
//! Windows looks in its own thumbnail cache first, so a thumbnail Explorer or Shile has made
//! before comes back quickly; otherwise the file type's thumbnail add-on makes one. Only real
//! thumbnails are asked for (never the type's icon: Shile draws icons itself), fitted inside a
//! square of the size asked, keeping the picture's shape. A file whose contents are only online
//! (OneDrive and the like) gets one only if Windows still has it: making it would download the file.

use std::path::Path;

use shile_core::thumbnails::{MAX_SIZE, Thumbnail, pixels};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY, SIIGBF_RESIZETOFIT,
    SIIGBF_THUMBNAILONLY,
};
use windows::core::PCWSTR;

use crate::bitmap::bitmap_bgra;

/// The thumbnail of `path`, its longer side at most `size` pixels; `None` if the file has none
/// (or can't be read). Call on a thread with COM set up.
pub fn thumbnail(path: &Path, size: u32) -> Option<Thumbnail> {
    use std::os::windows::ffi::OsStrExt as _;
    let size = size.clamp(1, MAX_SIZE);
    // The shell doesn't take the `\\?\` long-path form, so the plain path is passed.
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is nul-terminated and outlives the call; no bind context.
    let factory: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }.ok()?;
    let side = i32::try_from(size).ok()?;
    let mut flags = SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY;
    // Making one for a file that's only online would download it.
    if crate::file_start::picture_is_here(path).is_err() {
        flags |= SIIGBF_INCACHEONLY;
    }
    // SAFETY: `factory` is valid; the bitmap returned is ours and deleted below.
    let bitmap = unsafe { factory.GetImage(SIZE { cx: side, cy: side }, flags) }.ok()?;
    // Some add-ons give a little more than asked; anything far bigger is refused.
    let read = bitmap_bgra(bitmap, size * 2);
    // SAFETY: the bitmap came from GetImage above and is deleted exactly once.
    if !unsafe { DeleteObject(bitmap.into()) }.as_bool() {
        log::debug!("couldn't free a thumbnail bitmap");
    }
    let (width, height, mut bgra) = read?;
    pixels::straighten(&mut bgra);
    Some(Thumbnail {
        width,
        height,
        bgra,
    })
}
