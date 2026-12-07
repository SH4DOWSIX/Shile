//! One preview open in the helper: a Windows previewer (preview handler) drawing a file into a
//! box window of the helper's, placed inside Shile's window. **Runs only in the preview helper**
//! (S8): the previewer is another program's add-on.
//!
//! The box is opened while still inside the helper's own hidden window, so a previewer that
//! takes its time (a big document) does so away from Shile; only once it has drawn is the box
//! moved into Shile's window ([`Hosted::place`]). Windows links the input of a window and its
//! child windows' programs, and a busy previewer inside Shile's window could otherwise make
//! Shile's window wait too.

use std::path::Path;

use shile_core::preview_host::protocol::{Colours, PixelRect, Placement};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, CreateSolidBrush, DeleteObject, FillRect, HDC, SetWindowRgn,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CLSIDFromString, CoCreateInstance, STGM_READ,
    STGM_SHARE_DENY_NONE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::{
    IInitializeWithItem, IPreviewHandler, IPreviewHandlerVisuals, IShellItem,
    SHCreateItemFromParsingName, SHCreateStreamOnFileEx,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, HWND_TOP, IsWindow, LWA_ALPHA, RegisterClassW, SW_HIDE, SW_SHOWNA,
    SWP_NOACTIVATE, SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WM_ERASEBKGND, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_LAYERED, WS_EX_NOPARENTNOTIFY,
};
use windows::core::{Interface as _, PCWSTR, w};

/// The box windows' class.
const BOX_CLASS: PCWSTR = w!("ShilePreviewBox");

/// Registers the box windows' class (once, before the first [`Hosted::open`]).
pub fn register_class() -> Result<(), String> {
    // SAFETY: registers a class with a static name and procedure.
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.message())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(box_procedure),
            hInstance: instance.into(),
            lpszClassName: BOX_CLASS,
            ..Default::default()
        };
        if RegisterClassW(&raw const class) == 0 {
            return Err("couldn't register the preview box".into());
        }
    }
    Ok(())
}

/// A box window's messages: its background is painted in the colour kept in its user data (the
/// previewer draws over it; this shows where it doesn't).
unsafe extern "system" fn box_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_ERASEBKGND {
        // SAFETY: `wparam` is the box's drawing surface for this message; the brush is made and
        // freed here.
        unsafe {
            let colour = GetWindowLongPtrW(window, GWLP_USERDATA) as u32;
            let mut area = RECT::default();
            if GetClientRect(window, &raw mut area).is_ok() {
                let brush = CreateSolidBrush(COLORREF(colour));
                FillRect(HDC(wparam.0 as *mut _), &raw const area, brush);
                let _freed = DeleteObject(brush.into());
            }
        }
        return LRESULT(1);
    }
    // SAFETY: everything else gets Windows' usual handling.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// A previewer showing one file in a box window.
pub struct Hosted {
    handler: IPreviewHandler,
    window: HWND,
    /// The window the box is inside now (the helper's hidden one at first).
    parent: HWND,
    /// Shile's window, where the box goes once it's shown.
    target: HWND,
    size: (i32, i32),
    clip: Option<PixelRect>,
}

impl Hosted {
    /// Opens `path` with the previewer `handler` (a class id) in a new box inside `parking` (the
    /// helper's hidden window), `size` real pixels big, to be placed in `target` (Shile's window).
    /// Call on the helper's main thread.
    pub fn open(
        path: &Path,
        handler: &str,
        parking: HWND,
        target: HWND,
        size: (i32, i32),
        colours: Colours,
    ) -> Result<Self, String> {
        let wide_handler: Vec<u16> = handler.encode_utf16().chain([0]).collect();
        // SAFETY: the string is nul-terminated and outlives the call.
        let class = unsafe { CLSIDFromString(PCWSTR(wide_handler.as_ptr())) }
            .map_err(|e| format!("not a previewer id {handler}: {}", e.message()))?;
        let (width, height) = (size.0.max(1), size.1.max(1));
        // SAFETY: a child of the helper's own hidden window, of the class registered above.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOPARENTNOTIFY | WS_EX_LAYERED,
                BOX_CLASS,
                PCWSTR::null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                width,
                height,
                Some(parking),
                None,
                GetModuleHandleW(None).ok().map(Into::into),
                None,
            )
        }
        .map_err(|e| format!("couldn't make the preview box: {}", e.message()))?;
        // SAFETY: `window` was just made by this thread.
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, colours.background as isize);
            // Fully opaque. Being "layered" gives the box a drawing surface of its own: Shile's
            // window is drawn by the graphics card and keeps none that child windows could draw
            // into, so previewers drawing the classic way (Windows' font previewer, Office's)
            // would otherwise not be seen at all.
            if let Err(e) = SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) {
                log::debug!("couldn't make the preview box opaque: {e}");
            }
        }
        let opened = start_previewer(&class, path, window, (width, height), colours);
        match opened {
            Ok(handler) => Ok(Self {
                handler,
                window,
                parent: parking,
                target,
                size: (width, height),
                clip: None,
            }),
            Err(e) => {
                // SAFETY: made above by this thread, destroyed once.
                let _gone = unsafe { DestroyWindow(window) };
                Err(e)
            }
        }
    }

    /// Puts the box inside Shile's window as `placement` says.
    pub fn place(&mut self, placement: Placement) {
        let parent = self.target;
        let rect = placement.rect;
        let clip = rect.intersect(&placement.clip);
        if !placement.shown || clip.is_empty() || rect.is_empty() {
            // SAFETY: our own box window.
            let _was_visible = unsafe { ShowWindow(self.window, SW_HIDE) };
            return;
        }
        // SAFETY: our own box window, moved into Shile's (a window of another program may be a
        // child window's parent; Explorer's preview pane works the same way).
        unsafe {
            if self.parent != parent {
                match SetParent(self.window, Some(parent)) {
                    Ok(_) => {
                        self.parent = parent;
                        // Some previewers (Windows' font previewer) lay out only when told their
                        // size after being shown: tell them again once placed.
                        self.size = (0, 0);
                    }
                    Err(e) => {
                        log::warn!("couldn't put the preview in Shile's window: {e}");
                        return;
                    }
                }
            }
            if let Err(e) = SetWindowPos(
                self.window,
                Some(HWND_TOP),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE,
            ) {
                log::debug!("couldn't move the preview: {e}");
            }
        }
        // Only the part not scrolled out of view is seen.
        let wanted_clip = (clip != rect).then_some(clip);
        if wanted_clip != self.clip {
            self.clip = wanted_clip;
            // SAFETY: the region (if any) is handed to Windows, which frees it.
            unsafe {
                let region = wanted_clip.map(|c| {
                    CreateRectRgn(
                        c.x - rect.x,
                        c.y - rect.y,
                        c.x - rect.x + c.width,
                        c.y - rect.y + c.height,
                    )
                });
                SetWindowRgn(self.window, region, true);
            }
        }
        // SAFETY: our own box window, shown without taking the keyboard from Shile.
        let _was_visible = unsafe { ShowWindow(self.window, SW_SHOWNA) };
        // The size last, once shown.
        let size = (rect.width, rect.height);
        if size != self.size {
            self.size = size;
            let area = RECT {
                left: 0,
                top: 0,
                right: size.0,
                bottom: size.1,
            };
            // SAFETY: the previewer is open in our box.
            if let Err(e) = unsafe { self.handler.SetRect(&raw const area) } {
                log::debug!("the previewer didn't take its new size: {e}");
            }
        }
    }

    /// Whether the box still exists (it goes with Shile's window if that closes).
    pub fn is_alive(&self) -> bool {
        // SAFETY: only asks about a window handle.
        unsafe { IsWindow(Some(self.window)) }.as_bool()
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // SAFETY: the previewer was opened in this box; both are let go once, here.
        unsafe {
            if let Err(e) = self.handler.Unload() {
                log::debug!("a previewer didn't close cleanly: {e}");
            }
            if self.is_alive() {
                let _gone = DestroyWindow(self.window);
            }
        }
    }
}

/// Makes the previewer, gives it the file and has it draw into `window`.
fn start_previewer(
    class: &windows::core::GUID,
    path: &Path,
    window: HWND,
    (width, height): (i32, i32),
    colours: Colours,
) -> Result<IPreviewHandler, String> {
    // Most previewers run inside this helper; some (32-bit ones) only in Windows' own preview
    // process, which the second kind of start reaches.
    // SAFETY: plain COM creation on this single-threaded COM thread.
    let handler: IPreviewHandler =
        unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER) }
            .map_err(|e| format!("the previewer didn't start: {}", e.message()))?;
    give_file(&handler, path)?;
    if let Ok(visuals) = handler.cast::<IPreviewHandlerVisuals>() {
        // SAFETY: plain calls on a live previewer; colours only.
        unsafe {
            let _background = visuals.SetBackgroundColor(COLORREF(colours.background));
            let _text = visuals.SetTextColor(COLORREF(colours.text));
        }
    }
    let area = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // SAFETY: `window` is our box; `area` outlives the call.
    unsafe {
        handler
            .SetWindow(window, &raw const area)
            .map_err(|e| format!("the previewer didn't take its window: {}", e.message()))?;
        handler
            .DoPreview()
            .map_err(|e| format!("the previewer couldn't show the file: {}", e.message()))?;
    }
    Ok(handler)
}

/// Gives the previewer the file, the way it asks for it: as a path, as a shell item, or as a
/// stream of its bytes, always read-only. The path comes first, as in other programs that show
/// previewers: some (Windows' font previewer) take a stream but then draw nothing from one.
fn give_file(handler: &IPreviewHandler, path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    // The shell doesn't take the `\\?\` long-path form, so the plain path is passed.
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let read_only = STGM_READ.0;
    // SAFETY: `wide` is nul-terminated and outlives each call; every interface is live.
    let given = unsafe {
        if let Ok(init) = handler.cast::<IInitializeWithFile>() {
            init.Initialize(PCWSTR(wide.as_ptr()), read_only)
        } else if let Ok(init) = handler.cast::<IInitializeWithItem>() {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .map_err(|e| format!("couldn't find the file: {}", e.message()))?;
            init.Initialize(&item, read_only)
        } else if let Ok(init) = handler.cast::<IInitializeWithStream>() {
            let stream = SHCreateStreamOnFileEx(
                PCWSTR(wide.as_ptr()),
                read_only | STGM_SHARE_DENY_NONE.0,
                0,
                false,
                None,
            )
            .map_err(|e| format!("couldn't open the file: {}", e.message()))?;
            init.Initialize(&stream, read_only)
        } else {
            return Err("the previewer takes files in no way Shile knows".into());
        }
    };
    given.map_err(|e| format!("the previewer couldn't read the file: {}", e.message()))
}
