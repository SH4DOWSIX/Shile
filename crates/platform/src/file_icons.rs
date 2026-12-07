//! Windows' own icons for files, as plain pixels, fetched on one background thread.
//!
//! - By extension: asks the shell what a file of that type looks like, *without* reading any file.
//! - Per file (programs, shortcuts, `.ico`): reads that file's own icon.
//!
//! Each request names the size it will be drawn at, in real pixels (the UI scale and the screen's
//! scaling both make it bigger than 16, and the icons view asks for big ones). The icon comes
//! from the smallest of Windows' icon sets (small, large, extra large, jumbo) that is at least
//! that big, so it's never stretched up; the app shrinks it to the exact size. A file type with
//! no real jumbo icon (Windows then puts its small one in a corner of a big empty square) gets
//! its extra large one instead.
//!
//! [`IconWorker`] owns a thread with COM set up (the shell needs it) and works through requests
//! newest first, so the rows on screen now come before ones scrolled past. The shell's icon lookup
//! isn't reliable from many threads at once, so the app keeps this to two workers: one for local
//! files and one for files across the network (whose lookups can wait on a slow server).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};
use shile_core::icon_key::IconKey;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SHGetImageList,
    SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE, SHIL_SMALL,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::PCWSTR;

use crate::bitmap::bitmap_bgra;

/// An icon's pixels: `width × height`, 4 bytes per pixel in blue, green, red, alpha order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconBitmap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels, row by row from the top.
    pub bgra: Vec<u8>,
}

/// Where finished icons go: the key, the size asked for, and the icon (`None` if Windows had
/// none). The icon is at least that size, often bigger.
pub type IconSink = Box<dyn Fn(IconKey, u32, Option<IconBitmap>) + Send>;

/// An icon asked for: which, and its size in real pixels.
type Request = (IconKey, u32);

/// The background icon thread.
pub struct IconWorker {
    queue: Arc<(Mutex<VecDeque<Request>>, Condvar)>,
}

impl IconWorker {
    /// Starts a thread called `name`. Finished icons are handed to `sink` (on that thread).
    pub fn start(name: &str, sink: IconSink) -> std::io::Result<Self> {
        let queue: Arc<(Mutex<VecDeque<Request>>, Condvar)> = Arc::default();
        let shared = queue.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || run(&shared, &sink))?;
        Ok(Self { queue })
    }

    /// Asks for an icon to be drawn `size` real pixels square. Newer requests are served first.
    pub fn request(&self, key: IconKey, size: u32) {
        let (lock, wake) = &*self.queue;
        lock.lock().push_back((key, size));
        wake.notify_one();
    }
}

fn run(queue: &(Mutex<VecDeque<Request>>, Condvar), sink: &IconSink) {
    // SAFETY: called once at the start of this thread, before any other COM use on it. The shell
    // icon functions require COM to be initialised on the calling thread.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if init.is_err() {
        log::warn!("icons: COM setup failed ({init:?}); trying anyway");
    }
    let (lock, wake) = queue;
    loop {
        let (key, size) = {
            let mut pending = lock.lock();
            loop {
                if let Some(key) = pending.pop_back() {
                    break key;
                }
                wake.wait(&mut pending);
            }
        };
        let fetch = || match &key {
            IconKey::Extension(ext) => icon_for_extension(ext, size),
            IconKey::File(path) => icon_for_file(path, size),
        };
        // The shell occasionally fails a lookup it answers a moment later (seen while its icon
        // cache warms up), so a miss is tried once more before giving up.
        let icon = fetch().or_else(|| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            fetch()
        });
        sink(key, size, icon);
    }
}

/// The icon Windows shows for files of type `extension`, at least `size` pixels square, without
/// touching any file.
pub fn icon_for_extension(extension: &str, size: u32) -> Option<IconBitmap> {
    let name = if extension.is_empty() {
        "file".to_owned()
    } else {
        format!("file.{extension}")
    };
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    shell_icon(&wide, FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES, size)
}

/// One file's own icon, at least `size` pixels square (reads the file: call off the UI thread). A
/// file whose contents are only online (or a shortcut to one) gets its type's: reading its own would
/// download it.
pub fn icon_for_file(path: &Path, size: u32) -> Option<IconBitmap> {
    if let Err(online) = crate::file_start::picture_is_here(path) {
        let extension = online.extension().unwrap_or_default().to_string_lossy();
        return icon_for_extension(&extension, size);
    }
    // The shell doesn't accept the `\?\` long-path form, so the plain path is passed.
    use std::os::windows::ffi::OsStrExt as _;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    shell_icon(
        &wide,
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Default::default(),
        size,
    )
}

/// No icon is bigger than this on a side (Windows' biggest icons are 256).
const MAX_ICON_SIDE: u32 = 512;

/// Windows' icon sets, smallest first.
const ICON_SETS: [u32; 4] = [SHIL_SMALL, SHIL_LARGE, SHIL_EXTRALARGE, SHIL_JUMBO];

/// A jumbo icon whose visible part reaches no further than this from its top left corner is a
/// small icon Windows put in a big empty square: the extra large one is used instead.
const FAKE_JUMBO_REACH: u32 = 64;

fn shell_icon(
    wide_path: &[u16],
    attributes: FILE_FLAGS_AND_ATTRIBUTES,
    extra: windows::Win32::UI::Shell::SHGFI_FLAGS,
    size: u32,
) -> Option<IconBitmap> {
    let mut info = SHFILEINFOW::default();
    // SAFETY: `wide_path` is null-terminated and outlives the call; `info` is a writable
    // SHFILEINFOW whose size is passed. Asking for the icon's index in Windows' icon sets returns
    // no icon handle, so there's nothing to free.
    let found = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | extra,
        )
    };
    if found == 0 {
        return None;
    }
    let (list, set) = icon_set_for(size)?;
    let bitmap = icon_from(&list, info.iIcon)?;
    if set == SHIL_JUMBO
        && shile_core::shrink::visible_reach(&bitmap.bgra, bitmap.width) <= FAKE_JUMBO_REACH
        && let Some(list) = icon_set(SHIL_EXTRALARGE)
    {
        return icon_from(&list, info.iIcon).or(Some(bitmap));
    }
    Some(bitmap)
}

/// Icon number `index` of the icon set `list`, as pixels.
fn icon_from(list: &IImageList, index: i32) -> Option<IconBitmap> {
    // SAFETY: `list` is a valid icon set and `index` an index Windows gave for it. We own the
    // returned icon and destroy it below.
    let icon = unsafe { list.GetIcon(index, ILD_TRANSPARENT.0) }.ok()?;
    if icon.is_invalid() {
        return None;
    }
    let bitmap = icon_pixels(icon);
    // SAFETY: the icon came from GetIcon above and is destroyed exactly once.
    if let Err(e) = unsafe { DestroyIcon(icon) } {
        log::debug!("could not free an icon: {e}");
    }
    bitmap
}

/// The smallest of Windows' icon sets whose icons are at least `size` pixels square (or the
/// biggest, if none is), with its number.
fn icon_set_for(size: u32) -> Option<(IImageList, u32)> {
    let mut biggest = None;
    for set in ICON_SETS {
        let Some(list) = icon_set(set) else {
            continue;
        };
        let (mut width, mut height) = (0, 0);
        // SAFETY: `list` is valid; both outputs are writable integers.
        if unsafe { list.GetIconSize(&mut width, &mut height) }.is_err() {
            continue;
        }
        if u32::try_from(width).is_ok_and(|w| w >= size) {
            return Some((list, set));
        }
        biggest = Some((list, set));
    }
    biggest
}

/// One of Windows' icon sets, by its documented number.
fn icon_set(set: u32) -> Option<IImageList> {
    // SAFETY: asks for one of Windows' own icon sets by its documented number.
    unsafe { SHGetImageList::<IImageList>(set as i32) }.ok()
}

/// Copies an icon's pixels out. Old icons without transparency get it from their mask.
fn icon_pixels(icon: HICON) -> Option<IconBitmap> {
    let mut parts = ICONINFO::default();
    // SAFETY: `icon` is a valid icon handle; `parts` receives two bitmaps we must delete.
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    let result = (|| {
        let (width, height, mut bgra) = bitmap_bgra(parts.hbmColor, MAX_ICON_SIDE)?;
        if bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
            // No alpha channel: transparency comes from the mask (black = visible).
            let (_, _, mask) = bitmap_bgra(parts.hbmMask, MAX_ICON_SIDE)?;
            for (px, m) in bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(mask.as_chunks::<4>().0)
            {
                px[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        Some(IconBitmap {
            width,
            height,
            bgra,
        })
    })();
    for bitmap in [parts.hbmColor, parts.hbmMask] {
        if !bitmap.is_invalid() {
            // SAFETY: these bitmaps were created for us by GetIconInfo and are deleted once.
            if !unsafe { DeleteObject(bitmap.into()) }.as_bool() {
                log::debug!("could not free an icon bitmap");
            }
        }
    }
    result
}

/// For tests that fetch icons without [`IconWorker`]: like it, they ask again when the shell has no
/// answer yet (more often than it, as a busy test computer takes longer).
#[cfg(test)]
pub(crate) fn asked_again(fetch: impl Fn() -> Option<IconBitmap>) -> Option<IconBitmap> {
    (0..20).find_map(|n| {
        std::thread::sleep(std::time::Duration::from_millis(50 * n.min(5)));
        fetch()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// The shell's icon lookup isn't reliable from several threads at once (the app uses one
    /// thread), so tests that call it directly take turns.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn com() -> parking_lot::MutexGuard<'static, ()> {
        let turn = ONE_AT_A_TIME.lock();
        // SAFETY: test threads may initialise COM; repeated calls are harmless.
        let _hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        turn
    }

    fn check(icon: &IconBitmap) {
        assert!(
            icon.width >= 16 && icon.height >= 16,
            "{}x{}",
            icon.width,
            icon.height
        );
        assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
        assert!(
            icon.bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
            "fully transparent"
        );
    }

    #[test]
    fn common_types_have_icons() {
        let _turn = com();
        for ext in ["txt", "pdf", "zip", "", "someunknownext"] {
            let icon = asked_again(|| icon_for_extension(ext, 16))
                .unwrap_or_else(|| panic!("no icon for {ext:?}"));
            check(&icon);
        }
    }

    #[test]
    fn bigger_sizes_come_from_bigger_icon_sets() {
        let _turn = com();
        let small = asked_again(|| icon_for_extension("txt", 16)).expect("small icon");
        let big = asked_again(|| icon_for_extension("txt", 40)).expect("big icon");
        assert!(big.width >= 40, "{}x{}", big.width, big.height);
        assert!(big.width > small.width);
        check(&big);
    }

    #[test]
    fn the_icons_view_gets_big_icons() {
        let _turn = com();
        // Text files have a real 256 px icon in Windows 10 and 11.
        let jumbo = asked_again(|| icon_for_extension("txt", 200)).expect("jumbo icon");
        assert!(jumbo.width >= 200, "{}x{}", jumbo.width, jumbo.height);
        assert!(
            shile_core::shrink::visible_reach(&jumbo.bgra, jumbo.width) > FAKE_JUMBO_REACH,
            "a real big icon, not a small one in a corner"
        );
        check(&jumbo);
    }

    #[test]
    fn a_program_has_its_own_icon() {
        let _turn = com();
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let program = Path::new(&windir).join("explorer.exe");
        let icon = asked_again(|| icon_for_file(&program, 16)).expect("explorer icon");
        check(&icon);
    }

    #[test]
    fn the_worker_delivers_requests() {
        let _turn = com();
        let (tx, rx) = mpsc::channel();
        let worker = IconWorker::start(
            "test-icons",
            Box::new(
                move |key, _size, icon| {
                    if tx.send((key, icon.is_some())).is_err() {}
                },
            ),
        )
        .expect("thread");
        worker.request(IconKey::Extension("txt".into()), 16);
        let (key, found) = rx.recv_timeout(Duration::from_secs(10)).expect("an answer");
        assert_eq!(key, IconKey::Extension("txt".into()));
        assert!(found);
    }
}
