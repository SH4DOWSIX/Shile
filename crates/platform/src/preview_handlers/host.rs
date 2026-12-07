//! The preview helper itself: what `shile.exe --preview-host` runs instead of Shile's window.
//!
//! It gets ready (COM, a hidden window to keep previews in until they're placed), says
//! [`Reply::Ready`], then carries out [`Command`]s read from its input, one per line, on its main
//! thread (previewers expect a single-threaded COM thread with a message loop). A thread of its
//! own reads the input and wakes the main thread for each command. When the input closes (Shile
//! quit, or let it go) every preview is closed and it quits.
//!
//! Answers go out on standard output, one per line; its log goes to standard error, which Shile
//! copies into its own.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead as _, Write as _};

use parking_lot::Mutex;
use shile_core::preview_host::protocol::{Command, Reply};
use shile_core::shell_menu::{decode, encode};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

use super::hosted::{self, Hosted};

/// "A command is waiting", posted to the hidden window.
const WAKE: u32 = WM_APP + 1;

/// What the input thread hands the main thread.
enum Incoming {
    Command(Command),
    /// The input closed (or said something unreadable): quit.
    Ended,
}

/// Commands read and not yet carried out, oldest first.
static INBOX: Mutex<VecDeque<Incoming>> = Mutex::new(VecDeque::new());

/// The open previews, by slot (main thread only).
struct HostState {
    parking: HWND,
    open: HashMap<u64, Hosted>,
}

thread_local! {
    static STATE: RefCell<Option<HostState>> = const { RefCell::new(None) };
    /// Commands are being carried out (a previewer may run the message loop meanwhile; the
    /// commands that arrive then wait for the one under way to finish).
    static HANDLING: Cell<bool> = const { Cell::new(false) };
}

/// Runs the helper; returns the process's exit code.
pub fn run() -> i32 {
    crate::helper_process::settle_start_cursor();
    match get_ready() {
        Ok(parking) => {
            STATE.with_borrow_mut(|state| {
                *state = Some(HostState {
                    parking,
                    open: HashMap::new(),
                });
            });
            let target = parking.0 as isize;
            let reader = std::thread::Builder::new()
                .name("preview-input".into())
                .spawn(move || read_input(target));
            if let Err(e) = reader {
                log::warn!("couldn't start reading commands: {e}");
                return 1;
            }
            say(&Reply::Ready);
            let mut message = MSG::default();
            // SAFETY: this thread's own message loop.
            while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
                // SAFETY: a message just taken from this thread's queue.
                unsafe {
                    let _translated = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
            // Every previewer is closed before the process ends.
            STATE.with_borrow_mut(|state| *state = None);
            0
        }
        Err(e) => {
            log::warn!("{e}");
            1
        }
    }
}

/// COM, the window classes and the hidden window previews are kept in until placed.
fn get_ready() -> Result<HWND, String> {
    // SAFETY: plain calls made before any window exists; positions are then real pixels, as
    // Shile's are.
    unsafe {
        if let Err(e) = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) {
            log::debug!("couldn't follow each screen's scale: {e}");
        }
        // Previewers expect a single-threaded COM thread that can use the clipboard and drag.
        OleInitialize(None).map_err(|e| format!("couldn't start COM: {}", e.message()))?;
    }
    hosted::register_class()?;
    // SAFETY: registers a class with a static name and procedure, then makes one window of it,
    // never shown.
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.message())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(parking_procedure),
            hInstance: instance.into(),
            lpszClassName: w!("ShilePreviewHost"),
            ..Default::default()
        };
        if RegisterClassW(&raw const class) == 0 {
            return Err("couldn't register the helper's window".into());
        }
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
            w!("ShilePreviewHost"),
            w!("Shile preview"),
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

/// The input thread: hands each command to the main thread, then says when the input ends.
fn read_input(target: isize) {
    let wake = || {
        // SAFETY: posting to the helper's own hidden window, which lives as long as the process.
        let posted =
            unsafe { PostMessageW(Some(HWND(target as *mut _)), WAKE, WPARAM(0), LPARAM(0)) };
        if let Err(e) = posted {
            log::debug!("couldn't wake the main thread: {e}");
        }
    };
    for line in std::io::stdin().lock().lines() {
        let incoming = match line.map(|l| decode::<Command>(&l)) {
            Ok(Ok(command)) => Incoming::Command(command),
            Ok(Err(e)) => {
                log::warn!("unreadable command: {e}");
                Incoming::Ended
            }
            Err(e) => {
                log::warn!("couldn't read a command: {e}");
                Incoming::Ended
            }
        };
        let ended = matches!(incoming, Incoming::Ended);
        INBOX.lock().push_back(incoming);
        wake();
        if ended {
            return;
        }
    }
    INBOX.lock().push_back(Incoming::Ended);
    wake();
}

/// The hidden window's messages: [`WAKE`] carries out the waiting commands.
unsafe extern "system" fn parking_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WAKE {
        carry_out_waiting();
        return LRESULT(0);
    }
    // SAFETY: everything else gets Windows' usual handling.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Carries out every waiting command, oldest first.
fn carry_out_waiting() {
    if HANDLING.get() {
        return;
    }
    HANDLING.set(true);
    loop {
        let next = INBOX.lock().pop_front();
        match next {
            None => break,
            Some(Incoming::Ended) => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                break;
            }
            Some(Incoming::Command(command)) => {
                STATE.with_borrow_mut(|state| {
                    if let Some(state) = state {
                        carry_out(state, command);
                    }
                });
            }
        }
    }
    HANDLING.set(false);
}

fn carry_out(state: &mut HostState, command: Command) {
    // Previews whose Shile window has closed went with it: let their previewers go.
    state.open.retain(|_, hosted| hosted.is_alive());
    match command {
        Command::Show {
            slot,
            id,
            path,
            handler,
            parent,
            placement,
            colours,
        } => {
            // The slot's previous file first, so two previewers don't run at once there.
            state.open.remove(&slot);
            let path = path.to_path_buf();
            let size = (placement.rect.width, placement.rect.height);
            let target = HWND(parent as isize as *mut _);
            match Hosted::open(&path, &handler, state.parking, target, size, colours) {
                Ok(mut hosted) => {
                    hosted.place(placement);
                    state.open.insert(slot, hosted);
                    say(&Reply::Shown { id });
                }
                Err(reason) => {
                    log::info!("no preview of {}: {reason}", path.display());
                    say(&Reply::Failed { id, reason });
                }
            }
        }
        Command::Place { slot, placement } => {
            if let Some(hosted) = state.open.get_mut(&slot) {
                hosted.place(placement);
            }
        }
        Command::Close { slot } => {
            state.open.remove(&slot);
        }
        Command::Ping { id } => say(&Reply::Pong { id }),
    }
}

/// Writes one answer to Shile.
fn say(reply: &Reply) {
    let line = match encode(reply) {
        Ok(line) => line,
        Err(e) => {
            log::warn!("couldn't write an answer: {e}");
            return;
        }
    };
    let mut out = std::io::stdout().lock();
    if let Err(e) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        // Shile has gone; nothing more to tell.
        log::debug!("couldn't answer Shile: {e}");
    }
}
