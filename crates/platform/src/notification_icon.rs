//! Shile's icon in the system tray (Windows calls the place the notification area), while Shile keeps
//! running in the background: a click asks for Shile, a right-click shows a menu of two lines, and
//! it can say once that Shile is still running.
//!
//! The icon belongs to a hidden window on a thread of its own, so its menu never holds up Shile.
//! When Explorer starts again (it crashed, or the user restarted it) the icon is put back, as it is
//! when Explorer wasn't ready for it yet. What the user asks for goes to the caller, on that thread.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::thread::JoinHandle;

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CopyIcon, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu,
    GetMessageW, HICON, IDI_APPLICATION, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR, LoadIconW,
    LoadImageW, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXICON, SM_CXSMICON, SM_MENUDROPALIGNMENT,
    SYSTEM_METRICS_INDEX, SetForegroundWindow, SetMenuDefaultItem, SetTimer, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED,
    WM_NULL, WM_TIMER, WM_USER, WNDCLASSW, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::menu_colours::{self, MenuColours};

const CLASS: PCWSTR = w!("ShileNotificationIcon");
/// The icon's number within its window.
const ICON: u32 = 1;
/// The mouse did something on the icon.
const ON_ICON: u32 = WM_APP + 1;
/// Say that Shile is still running.
const SAY: u32 = WM_APP + 2;
/// Take the icon away and end.
const END: u32 = WM_APP + 3;
/// The icon was chosen with the keyboard (`NIN_KEYSELECT`).
const KEY_SELECT: u32 = WM_USER + 1;
/// The timer that tries again to put the icon there, and how often it does.
const TRY_AGAIN: usize = 1;
const TRY_AGAIN_MS: u32 = 3000;

const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;

/// [`Shared::window`] once the icon is no longer wanted.
const ENDED: isize = -1;

/// What the user asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Open Shile.
    Open,
    /// Quit it.
    Quit,
}

/// The icon's words.
#[derive(Clone, Copy, Debug)]
pub struct Wording {
    /// Shown while the pointer rests on it.
    pub name: &'static str,
    /// The menu's lines.
    pub open: &'static str,
    pub quit: &'static str,
    /// What [`NotificationIcon::say_still_running`] says.
    pub still_running: &'static str,
    pub how_to_quit: &'static str,
}

/// The icon, there until this is dropped.
pub struct NotificationIcon {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// What both threads know.
struct Shared {
    /// The icon's window, as a number: 0 until there is one, [`ENDED`] once it isn't wanted.
    window: AtomicIsize,
    colours: Mutex<MenuColours>,
}

impl NotificationIcon {
    /// Puts the icon there (returns at once). `asked` is called on the icon's own thread.
    pub fn show(
        wording: Wording,
        colours: MenuColours,
        asked: impl Fn(Asked) + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            window: AtomicIsize::new(0),
            colours: Mutex::new(colours),
        });
        let theirs = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("notification-icon".into())
            .spawn(move || {
                if let Err(e) = run(wording, theirs, Box::new(asked)) {
                    log::error!("no icon in the system tray: {e}");
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Draws the menu in `colours` from now on.
    pub fn set_colours(&self, colours: MenuColours) {
        *self.shared.colours.lock() = colours;
    }

    /// Says that Shile is still running, in one of Windows' notifications.
    pub fn say_still_running(&self) {
        self.tell(SAY);
    }

    /// Takes the icon away; the thread given ends once it has gone (waited for when quitting:
    /// otherwise Windows may show it until the pointer passes over it).
    pub fn take_away(mut self) -> Option<JoinHandle<()>> {
        self.thread.take()
    }

    fn tell(&self, message: u32) {
        match self.shared.window.load(Ordering::SeqCst) {
            0 | ENDED => {}
            window => post(window, message),
        }
    }
}

impl Drop for NotificationIcon {
    fn drop(&mut self) {
        // One without a window yet sees this as soon as it has one.
        match self.shared.window.swap(ENDED, Ordering::SeqCst) {
            0 | ENDED => {}
            window => post(window, END),
        }
    }
}

fn post(window: isize, message: u32) {
    let window = HWND(window as *mut core::ffi::c_void);
    // SAFETY: posting a plain message; if the window has gone, Windows says so.
    if let Err(e) = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) } {
        log::debug!("the icon in the system tray has gone: {e}");
    }
}

/// What the icon's window works with, on its own thread.
struct State {
    wording: Wording,
    shared: Arc<Shared>,
    asked: Box<dyn Fn(Asked)>,
    /// Explorer says with this message that there's a new taskbar.
    new_taskbar: u32,
    /// Windows took the icon.
    there: Cell<bool>,
    /// The picture given to Windows, at the size for the taskbar's screen.
    picture: Cell<HICON>,
    menu_open: Cell<bool>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

/// Makes the hidden window and answers its messages until the icon isn't wanted any more.
fn run(
    wording: Wording,
    shared: Arc<Shared>,
    asked: Box<dyn Fn(Asked)>,
) -> windows::core::Result<()> {
    // SAFETY: registers a class with a static name and procedure (once more is refused, which is
    // fine: it's the same), makes one window of it, never shown, and runs its message loop, all on
    // this thread. Not a message-only window: those don't hear of a new taskbar.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let _made_or_there = RegisterClassW(&raw const class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let new_taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        // Heard also by a Shile running as administrator.
        if let Err(e) = ChangeWindowMessageFilterEx(window, new_taskbar, MSGFLT_ALLOW, None) {
            log::debug!("a new taskbar may not be heard of: {e}");
        }
        let state = Rc::new(State {
            wording,
            shared: Arc::clone(&shared),
            asked,
            new_taskbar,
            there: Cell::new(false),
            picture: Cell::new(HICON::default()),
            menu_open: Cell::new(false),
        });
        STATE.with(|s| *s.borrow_mut() = Some(Rc::clone(&state)));
        let number = window.0 as isize;
        if shared
            .window
            .compare_exchange(0, number, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            // Taken away before it was there.
            return DestroyWindow(window);
        }
        state.put_there(window);
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            let _translated = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        let picture = state.picture.take();
        if !picture.is_invalid() {
            drop(DestroyIcon(picture));
        }
    }
    Ok(())
}

impl State {
    /// Puts the icon in the system tray; tries again later if Explorer isn't ready for it.
    fn put_there(&self, window: HWND) {
        let mut data = self.data(window);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = ON_ICON;
        data.hIcon = self.new_picture(window);
        fill(&mut data.szTip, self.wording.name);
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: `data` is filled in for these messages, with its true size, and `window` is this
        // thread's own.
        let there = unsafe {
            // One already there (Explorer took it, but answered too late) is brought up to date.
            let there = Shell_NotifyIconW(NIM_ADD, &raw const data).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &raw const data).as_bool();
            if there {
                let _version_set = Shell_NotifyIconW(NIM_SETVERSION, &raw const data);
                drop(KillTimer(Some(window), TRY_AGAIN));
            } else {
                SetTimer(Some(window), TRY_AGAIN, TRY_AGAIN_MS, None);
            }
            there
        };
        self.there.set(there);
        if !there {
            log::debug!("Windows didn't take the icon in the system tray yet");
        }
    }

    fn take_away(&self, window: HWND) {
        let data = self.data(window);
        // SAFETY: as in `put_there`.
        let _was_there = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
        self.there.set(false);
    }

    fn data(&self, window: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
            hWnd: window,
            uID: ICON,
            ..Default::default()
        }
    }

    /// Shile's icon at the size small icons have on the taskbar's screen; the last one is let go.
    fn new_picture(&self, window: HWND) -> HICON {
        let picture = picture(window, SM_CXSMICON);
        let last = self.picture.replace(picture);
        if !last.is_invalid() {
            // SAFETY: made by `picture` for this window alone; Windows keeps its own copy.
            drop(unsafe { DestroyIcon(last) });
        }
        picture
    }

    fn say_still_running(&self, window: HWND) {
        if !self.there.get() {
            return;
        }
        let mut data = self.data(window);
        data.uFlags = NIF_INFO;
        fill(&mut data.szInfoTitle, self.wording.still_running);
        fill(&mut data.szInfo, self.wording.how_to_quit);
        data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
        data.hBalloonIcon = picture(window, SM_CXICON);
        // SAFETY: as in `put_there`; the picture is Shile's own, let go once Windows has copied it.
        unsafe {
            if !Shell_NotifyIconW(NIM_MODIFY, &raw const data).as_bool() {
                log::debug!("Windows didn't say that Shile is still running");
            }
            if !data.hBalloonIcon.is_invalid() {
                drop(DestroyIcon(data.hBalloonIcon));
            }
        }
    }

    /// Shows the menu at `x`, `y` and does what's chosen.
    fn show_menu(&self, window: HWND, x: i32, y: i32) {
        if self.menu_open.replace(true) {
            return;
        }
        menu_colours::follow(*self.shared.colours.lock(), window);
        let chosen = self.pick(window, x, y);
        self.menu_open.set(false);
        match chosen {
            Ok(MENU_OPEN) => (self.asked)(Asked::Open),
            Ok(MENU_QUIT) => (self.asked)(Asked::Quit),
            Ok(_) => {}
            Err(e) => log::warn!("the menu of the icon in the system tray: {e}"),
        }
    }

    fn pick(&self, window: HWND, x: i32, y: i32) -> windows::core::Result<usize> {
        // SAFETY: a menu made, shown and destroyed here, with text that outlives each call. Being in
        // front first, and the empty message afterwards, are what makes such a menu close when the
        // user clicks elsewhere (Windows' documentation asks for both).
        unsafe {
            let menu = CreatePopupMenu()?;
            let made = AppendMenuW(
                menu,
                MF_STRING,
                MENU_OPEN,
                &HSTRING::from(self.wording.open),
            )
            .and_then(|()| AppendMenuW(menu, MF_SEPARATOR, 0, None))
            .and_then(|()| {
                let quit = HSTRING::from(self.wording.quit);
                AppendMenuW(menu, MF_STRING, MENU_QUIT, &quit)
            })
            // What a plain click does is in bold, as in other programs' menus here.
            .and_then(|()| SetMenuDefaultItem(menu, 0, 1));
            let mut chosen = 0;
            if made.is_ok() {
                let _in_front = SetForegroundWindow(window);
                let side = if GetSystemMetricsForDpi(SM_MENUDROPALIGNMENT, 96) == 0 {
                    TPM_LEFTALIGN
                } else {
                    TPM_RIGHTALIGN
                };
                let how = side | TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
                chosen = TrackPopupMenuEx(menu, how.0, x, y, window, None).0;
                drop(PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)));
            }
            drop(DestroyMenu(menu));
            made.map(|()| usize::try_from(chosen).unwrap_or(0))
        }
    }

    /// Answers `message`; `false` leaves it to Windows.
    fn hear(&self, window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
        match message {
            ON_ICON => {
                // With version 4 of the icon's messages: what happened, and where.
                match low(lparam.0) {
                    NIN_SELECT | KEY_SELECT | NIN_BALLOONUSERCLICK => (self.asked)(Asked::Open),
                    WM_CONTEXTMENU => {
                        let (x, y) = point(wparam.0);
                        self.show_menu(window, x, y);
                    }
                    _ => {}
                }
            }
            SAY => self.say_still_running(window),
            END => {
                // SAFETY: closes this thread's menu, if one is open, and its own window.
                unsafe {
                    if self.menu_open.get() {
                        drop(EndMenu());
                    }
                    self.take_away(window);
                    drop(DestroyWindow(window));
                }
            }
            // Another program asks Shile to end.
            WM_CLOSE => (self.asked)(Asked::Quit),
            WM_TIMER if wparam.0 == TRY_AGAIN => self.put_there(window),
            WM_DPICHANGED if self.there.get() => self.put_there(window),
            _ if message == self.new_taskbar => self.put_there(window),
            _ => return false,
        }
        true
    }
}

/// Shile's own icon (a program without one: Windows' plain one), at the size `metric` names.
fn picture(window: HWND, metric: SYSTEM_METRICS_INDEX) -> HICON {
    // SAFETY: loads icon number 1 of this program, asking for its own copy at that size.
    unsafe {
        let size = GetSystemMetricsForDpi(metric, GetDpiForWindow(window));
        let loaded = GetModuleHandleW(None).and_then(|program| {
            let number_one = PCWSTR(std::ptr::without_provenance(1));
            let program = Some(program.into());
            LoadImageW(program, number_one, IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
        });
        match loaded {
            Ok(icon) => HICON(icon.0),
            Err(e) => {
                log::debug!("Shile's icon isn't in the program: {e}");
                // A copy: Windows' own mustn't be let go.
                LoadIconW(None, IDI_APPLICATION)
                    .and_then(|icon| CopyIcon(icon))
                    .unwrap_or_default()
            }
        }
    }
}

/// Copies `text` into one of the structure's fixed spaces, cut to fit, with the zero that ends it.
fn fill(space: &mut [u16], text: &str) {
    let room = space.len().saturating_sub(1);
    let mut end = 0;
    for letter in text.chars() {
        let units = letter.len_utf16();
        if end + units > room {
            break;
        }
        letter.encode_utf16(&mut space[end..end + units]);
        end += units;
    }
    space[end..].fill(0);
}

/// The lower half of a message's number.
fn low(value: isize) -> u32 {
    (value & 0xFFFF) as u32
}

/// The two signed coordinates packed in a message's number (a screen left of the main one has
/// negative ones).
fn point(value: usize) -> (i32, i32) {
    let signed = |half: usize| i32::from((half & 0xFFFF) as u16 as i16);
    (signed(value), signed(value >> 16))
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        // SAFETY: ends this thread's own message loop.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // Not borrowed while answering: an open menu lets further messages in.
    let state = STATE.with(|s| s.borrow().clone());
    // Never lets a panic out into Windows.
    let heard = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        state.is_some_and(|state| state.hear(window, message, wparam, lparam))
    }));
    match heard {
        Ok(true) => LRESULT(0),
        // SAFETY: everything else gets Windows' usual handling.
        Ok(false) => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        Err(_) => {
            log::error!("a message to the icon in the system tray went wrong");
            LRESULT(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_to_fit_between_whole_letters() {
        let mut space = [7_u16; 6];
        fill(&mut space, "Shile");
        assert_eq!(String::from_utf16_lossy(&space), "Shile\0");
        fill(&mut space, "abcd\u{1F600}");
        assert_eq!(String::from_utf16_lossy(&space), "abcd\0\0");
    }

    #[test]
    fn a_place_left_of_the_main_screen_is_negative() {
        assert_eq!(point(0x0410_FF38), (-200, 0x0410));
    }

    /// Taken away at once, whether or not its window was there yet.
    #[test]
    fn an_icon_taken_away_ends_its_thread() {
        let wording = Wording {
            name: "Shile test",
            open: "Open",
            quit: "Quit",
            still_running: "",
            how_to_quit: "",
        };
        for wait in [0, 200] {
            let icon = NotificationIcon::show(wording, MenuColours::LikeWindows, |_| {})
                .unwrap_or_else(|e| panic!("{e}"));
            std::thread::sleep(std::time::Duration::from_millis(wait));
            let thread = icon.take_away().unwrap_or_else(|| panic!("its thread"));
            assert!(thread.join().is_ok());
        }
    }
}
