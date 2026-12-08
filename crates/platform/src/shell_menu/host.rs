//! The menu helper itself: what `shile.exe --shell-host` runs instead of Shile's window.
//!
//! It gets ready (a hidden window to own the menu, COM, the process reference add-ons may hold,
//! a spare also loads Windows' add-ons with a few unshown menus: [`super::menu::warm_up`]), says
//! [`HostMessage::Ready`] and waits for one [`MenuRequest`] on its input. It shows that menu,
//! says what was picked, runs Windows' entry if one was picked (or runs the one the request
//! names at once, without showing the menu), then stays only as long as that
//! entry's windows or work need it ([`super::keep_alive`]) and quits. Each helper shows one menu,
//! so an add-on that misbehaves can't spoil the next one. If its input closes before a request
//! comes (Shile quit), it quits at once.
//!
//! When the request carries a look, the menu is painted in Shile's style ([`super::paint`]).
//!
//! Messages to Shile go out on standard output, one per line; its log goes to standard error,
//! which Shile copies into its own.

use std::cell::RefCell;
use std::io::{BufRead as _, Write as _};

use shile_core::shell_menu::{Choice, HostMessage, MenuRequest, decode, encode, verb_listed};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleFlushClipboard, OleInitialize};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{IContextMenu2, IContextMenu3};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW, HMENU,
    KillTimer, MSG, RegisterClassW, SetForegroundWindow, SetTimer, TranslateMessage,
    WINDOW_EX_STYLE, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_TIMER,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Interface as _, w};

use super::keep_alive::{Lifetime, Linger};
use super::menu::{Menu, Picked};
use super::paint;
use crate::menu_colours::{self, MenuColours};

/// The timer that checks whether a used helper may quit.
const LINGER_TIMER: usize = 1;
const LINGER_TICK_MS: u32 = 250;
/// The timer that tells Shile the open menu is still answering ([`HostMessage::Alive`]). Windows
/// keeps delivering it while the menu is open, unless an add-on hangs the menu.
const HEARTBEAT_TIMER: usize = 2;
const HEARTBEAT_MS: u32 = 1000;

thread_local! {
    /// The shell menu on screen, for the messages that fill its submenus.
    static SHOWN: RefCell<Option<windows::Win32::UI::Shell::IContextMenu>> = const { RefCell::new(None) };
}

/// Runs the helper; returns the process's exit code. `fonts` are Shile's bundled font files,
/// for painting the menu in Shile's font.
pub fn run(fonts: &[&[u8]]) -> i32 {
    match serve(fonts) {
        Ok(()) => 0,
        Err(e) => {
            log::warn!("{e}");
            say(&HostMessage::Failed(e));
            1
        }
    }
}

fn serve(fonts: &[&[u8]]) -> Result<(), String> {
    crate::helper_process::settle_start_cursor();
    // SAFETY: plain calls made before any window exists. Menus are then drawn sharply on every
    // screen, and positions are real pixels, as Shile's are.
    unsafe {
        if let Err(e) = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) {
            log::debug!("couldn't follow each screen's scale: {e}");
        }
        // Add-ons expect a single-threaded COM thread that can use the clipboard and drag.
        OleInitialize(None).map_err(|e| format!("couldn't start COM: {}", e.message()))?;
    }
    let window = hidden_window()?;
    paint::load_fonts(fonts);
    let lifetime = Lifetime::offer();
    // A spare waits ahead of need: time enough to make its first menu quick. A helper started
    // for a menu wanted now skips it.
    if std::env::args_os().any(|argument| argument == super::client::SPARE_ARGUMENT) {
        super::menu::warm_up();
    }
    say(&HostMessage::Ready);

    let mut line = String::new();
    let read = std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| format!("couldn't read the request: {e}"))?;
    if read == 0 {
        // Shile quit (or let this spare go) before asking for anything.
        return Ok(());
    }
    let request: MenuRequest = decode(&line).map_err(|e| format!("unreadable request: {e}"))?;
    let colours = if request.dark {
        MenuColours::Dark
    } else {
        MenuColours::Light
    };
    menu_colours::follow(colours, window);
    let menu = Menu::make(&request)?;
    if let Some(verb) = &request.run {
        run_at_once(&menu, verb, &request, window, &lifetime);
        return Ok(());
    }
    if let Some(look) = &request.look {
        paint::start(look, request.x, request.y);
    }
    SHOWN.with(|shown| *shown.borrow_mut() = Some(menu.shell().clone()));
    say(&HostMessage::Shown);
    // SAFETY: `window` is the helper's own; the timer is stopped with the menu.
    let beating = unsafe { SetTimer(Some(window), HEARTBEAT_TIMER, HEARTBEAT_MS, None) } != 0;
    let picked = menu.track(window, request.x, request.y);
    paint::stop();
    if beating {
        // SAFETY: the timer set above, on the helper's own window.
        if let Err(e) = unsafe { KillTimer(Some(window), HEARTBEAT_TIMER) } {
            log::debug!("couldn't stop the heartbeat: {e}");
        }
    }
    // The keyboard goes back to Shile, unless the menu was closed by clicking another program
    // (that one is in front now and stays there).
    let give_back = || {
        // SAFETY: plain calls; Windows ignores a window that's gone.
        unsafe {
            if GetForegroundWindow() == window {
                let _front = SetForegroundWindow(HWND(request.return_to as *mut _));
            }
        }
    };
    match picked {
        Picked::Nothing => {
            give_back();
            say(&HostMessage::Chose(Choice::Nothing));
        }
        Picked::Own(id) => {
            give_back();
            say(&HostMessage::Chose(Choice::Own(id)));
        }
        Picked::Windows { verb, .. } if verb_listed(&request.taken, &verb) => {
            give_back();
            say(&HostMessage::Chose(Choice::Taken(verb)));
        }
        Picked::Windows { offset, verb } => {
            log::info!("running Windows' menu entry {verb:?}");
            say(&HostMessage::Chose(Choice::Windows(verb)));
            if let Err(e) = menu.run(offset, &request, window) {
                // Cancelled by the user in its own window, or refused: Windows has said why.
                log::info!("Windows' menu entry ended: {e}");
            }
            linger(window, &lifetime, &request);
            keep_clipboard();
        }
    }
    SHOWN.with(|shown| shown.borrow_mut().take());
    Ok(())
}

/// Runs Windows' entry `verb` without showing the menu (the Properties card's "Windows'
/// Properties…" button), then stays while the window it opened needs the helper.
fn run_at_once(menu: &Menu, verb: &str, request: &MenuRequest, window: HWND, lifetime: &Lifetime) {
    say(&HostMessage::Shown);
    let Some(offset) = menu.find(verb) else {
        log::info!("Windows' menu has no {verb:?} entry for these items");
        say(&HostMessage::Chose(Choice::Nothing));
        return;
    };
    log::info!("running Windows' menu entry {verb:?} at once");
    say(&HostMessage::Chose(Choice::Windows(verb.to_owned())));
    if let Err(e) = menu.run(offset, request, window) {
        log::info!("Windows' menu entry ended: {e}");
    }
    linger(window, lifetime, request);
}

/// After running an entry: keeps the helper (and its windows) going until it may quit. If
/// nothing came to the front meanwhile, Shile gets the keyboard back.
fn linger(window: HWND, lifetime: &Lifetime, request: &MenuRequest) {
    // SAFETY: `window` is the helper's own; the timer goes with it.
    if unsafe { SetTimer(Some(window), LINGER_TIMER, LINGER_TICK_MS, None) } == 0 {
        log::warn!("couldn't set the helper's timer; quitting now");
        return;
    }
    let mut linger = Linger::start();
    let mut ticks = 0u32;
    let mut message = MSG::default();
    // SAFETY: a standard message loop on the helper's (only UI) thread.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
        if message.message == WM_TIMER && message.hwnd == window {
            ticks += 1;
            // A moment after the entry ran, the hidden window still in front means the entry
            // opened nothing: hand the keyboard back to Shile.
            // SAFETY: plain call.
            if ticks == 2 && unsafe { GetForegroundWindow() } == window {
                // SAFETY: plain call with the window Shile named (ignored if it's gone).
                let _front = unsafe { SetForegroundWindow(HWND(request.return_to as *mut _)) };
            }
            if linger.may_quit(lifetime, window) {
                break;
            }
            continue;
        }
        // SAFETY: a message just taken from this thread's queue.
        unsafe {
            let _translated = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Leaves what an entry put on the clipboard (Windows' Cut in the Recycle Bin, an add-on's
/// Copy) there after the helper quits: until now the clipboard only pointed into the helper.
/// Does nothing if the clipboard isn't the helper's.
fn keep_clipboard() {
    // SAFETY: plain call on the helper's OLE thread.
    if let Err(e) = unsafe { OleFlushClipboard() } {
        log::debug!("couldn't leave the clipboard's contents behind: {e}");
    }
}

/// Makes the hidden window that owns the menu (and dialogs the entries open).
fn hidden_window() -> Result<HWND, String> {
    // SAFETY: registers a class with a static name and procedure, then makes one window of it,
    // never shown.
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.message())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_procedure),
            hInstance: instance.into(),
            lpszClassName: w!("ShileShellHost"),
            ..Default::default()
        };
        if RegisterClassW(&raw const class) == 0 {
            return Err("couldn't register the helper's window".into());
        }
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
            w!("ShileShellHost"),
            w!("Shile menu"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| format!("couldn't make the helper's window: {}", e.message()))
    }
}

/// The hidden window's messages: the ones that fill the shell menu's submenus ("Send to",
/// "Open with", add-ons' own) go to the menu; entries painted in Shile's style are measured and
/// drawn by the painter.
unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_TIMER && wparam.0 == HEARTBEAT_TIMER {
        say(&HostMessage::Alive);
        return LRESULT(0);
    }
    let usual = || {
        // SAFETY: everything the shell menu doesn't take gets Windows' usual handling.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    };
    match message {
        WM_INITMENUPOPUP => {
            // Windows and the add-ons fill the menu first; then it's painted.
            let result = to_shell(message, wparam, lparam).unwrap_or_else(usual);
            paint::prepare(HMENU(wparam.0 as *mut _));
            result
        }
        WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => {
            paint::message(message, wparam, lparam, &to_shell)
                .or_else(|| to_shell(message, wparam, lparam))
                .unwrap_or_else(usual)
        }
        _ => usual(),
    }
}

/// Passes a menu message to the shell menu on screen; `None` if it didn't take it.
fn to_shell(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let shell = SHOWN.with(|shown| shown.borrow().clone())?;
    let mut result = LRESULT(0);
    // SAFETY: the menu is live (held above); the message's values are passed on as Windows gave
    // them, and `result` is a local.
    unsafe {
        if let Ok(menu) = shell.cast::<IContextMenu3>() {
            menu.HandleMenuMsg2(message, wparam, lparam, Some(&raw mut result))
                .ok()
                .map(|()| result)
        } else if let Ok(menu) = shell.cast::<IContextMenu2>() {
            menu.HandleMenuMsg(message, wparam, lparam)
                .ok()
                .map(|()| LRESULT(0))
        } else {
            None
        }
    }
}

/// Tells Shile something (one line on standard output).
fn say(message: &HostMessage) {
    let line = match encode(message) {
        Ok(line) => line,
        Err(e) => {
            log::warn!("couldn't write a message: {e}");
            return;
        }
    };
    let mut out = std::io::stdout().lock();
    if let Err(e) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        // Shile has gone; nothing more to tell.
        log::debug!("couldn't tell Shile: {e}");
    }
}
