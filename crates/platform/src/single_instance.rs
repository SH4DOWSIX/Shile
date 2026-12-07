//! One running Shile for each user (Phase 7 task 1): finding the Shile that's already running and
//! handing it what this one was started to show.
//!
//! The first Shile holds a named mutex ([`claim`]) and listens on a hidden message-only window of
//! that name, on a thread of its own, so it answers even while its windows are still starting. A
//! later one finds the mutex taken, sends its text to that window (`WM_COPYDATA`), lets that Shile
//! come to the front, and ends. Both are Windows' own, seen only in this sign-in session.
//!
//! A Shile that's closing refuses ([`stop_listening`]): the new one then waits for it to finish
//! saving and starts normally. If nothing answers for [`PATIENCE`], the new one starts on its own
//! rather than not at all.
//!
//! Any program of the user's could send such a message, so it's treated as untrusted text: the
//! receiver checks it and only ever shows folders.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Console::FreeConsole;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW,
    GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, MSG, RegisterClassW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR, w};

/// How long a new Shile tries to reach the one that's running before starting on its own.
const PATIENCE: Duration = Duration::from_secs(10);
/// The pause between tries.
const RETRY: Duration = Duration::from_millis(30);
/// How long one message may take to be answered, in milliseconds.
const ANSWER_MS: u32 = 2000;

/// Marks a message as Shile's, and as the answer, that it was taken.
const MARK: usize = 0x5348_4C31;

const CLASS: PCWSTR = w!("ShileInstance");

/// What became of starting.
pub enum Claim {
    /// This is the only Shile: keep this while it runs.
    First(Instance),
    /// The Shile already running took the message: end.
    HandedOver,
    /// Another one runs but didn't answer (or Windows couldn't say): start anyway.
    Alone,
}

/// Being the one running Shile; given up when dropped.
pub struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the mutex made in `take`, closed once.
        if let Err(e) = unsafe { CloseHandle(self.0) } {
            log::debug!("couldn't let go of being the running Shile: {e}");
        }
    }
}

type Take = Box<dyn Fn(&[u16]) -> bool + Send + Sync>;

/// What the listening window hands messages to. One for the process: it has one such window.
static LISTENER: OnceLock<Take> = OnceLock::new();
static CLOSING: AtomicBool = AtomicBool::new(false);

/// Becomes the running Shile called `name`, or hands `message` to the one that is. May wait for
/// one that's starting or closing, so it's called before there's a window. As the first one,
/// `take` is given each later Shile's message on another thread, and says whether it could be used.
pub fn claim(
    name: &str,
    message: &[u16],
    take: impl Fn(&[u16]) -> bool + Send + Sync + 'static,
) -> Claim {
    let name = HSTRING::from(name);
    let started = Instant::now();
    loop {
        match take_name(&name) {
            Ok(Some(instance)) => {
                listen(name, Box::new(take));
                return Claim::First(instance);
            }
            Ok(None) => {}
            Err(e) => {
                log::warn!("couldn't tell whether Shile is already running: {e}");
                return Claim::Alone;
            }
        }
        if hand_over(&name, message) {
            return Claim::HandedOver;
        }
        if started.elapsed() > PATIENCE {
            log::warn!("the Shile already running didn't answer; starting another");
            return Claim::Alone;
        }
        std::thread::sleep(RETRY);
    }
}

/// Hands `message` to the running Shile called `name`, after [`Claim::HandedOver`]: something more
/// was found out. `false` if it's gone.
pub fn add(name: &str, message: &[u16]) -> bool {
    hand_over(&HSTRING::from(name), message)
}

/// Gives up this process's console window, if it has one (debug builds), so a Shile that only has
/// something to pass on doesn't keep one on the screen.
pub fn leave_console() {
    // SAFETY: nothing is asked of the console afterwards; writing to it then just fails.
    if let Err(e) = unsafe { FreeConsole() } {
        log::debug!("no console to leave: {e}");
    }
}

/// From now on later Shiles are refused, and wait for this one to end: it's closing.
pub fn stop_listening() {
    CLOSING.store(true, Ordering::SeqCst);
}

/// Whether this process runs as administrator.
pub fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let size = u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or(0);
    let mut written = 0;
    // SAFETY: this process's own token, opened only to ask and closed once; `elevation` is the
    // structure this question fills in, with its true size.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).is_err() {
            return false;
        }
        let asked = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size,
            &raw mut written,
        );
        if let Err(e) = CloseHandle(token) {
            log::debug!("couldn't close the process token: {e}");
        }
        asked.is_ok() && elevation.TokenIsElevated != 0
    }
}

/// Holds `name` until this process ends, so the installer can tell that this program is open.
pub fn show_running(name: &str) {
    match open_name(&HSTRING::from(name)) {
        // Never closed by hand: Windows does it as the very last thing of the process. Held also if
        // another Shile of this path has it: that one may end first.
        Ok((instance, _)) => std::mem::forget(instance),
        Err(e) => log::warn!("the installer won't see that Shile is open: {e}"),
    }
}

/// Takes the name, unless another process has it.
fn take_name(name: &HSTRING) -> windows::core::Result<Option<Instance>> {
    // Dropping it closes this process's handle: the other one's stays.
    open_name(name).map(|(instance, taken)| (!taken).then_some(instance))
}

/// Holds the name, and says whether another handle had it already.
fn open_name(name: &HSTRING) -> windows::core::Result<(Instance, bool)> {
    // SAFETY: `name` is a null-terminated string that outlives the call; the last error is read
    // straight after the call that set it.
    let (mutex, taken) = unsafe {
        let mutex = CreateMutexW(None, false, name)?;
        (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    Ok((Instance(mutex), taken))
}

/// Sends `message` to the running Shile. `false` if it isn't listening (yet, or any more).
fn hand_over(name: &HSTRING, message: &[u16]) -> bool {
    let Ok(bytes) = u32::try_from(size_of_val(message)) else {
        return false;
    };
    let data = COPYDATASTRUCT {
        dwData: MARK,
        cbData: bytes,
        lpData: message.as_ptr().cast_mut().cast(),
    };
    let mut answer = 0_usize;
    // SAFETY: the names are null-terminated; `data` and the text it points at outlive the call,
    // which waits for the answer (Windows copies them to the other process, which only reads).
    unsafe {
        let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, name) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&raw mut process));
        // This one was just started by the user, so it may pass on the right to come forward.
        if let Err(e) = AllowSetForegroundWindow(process) {
            log::debug!("the running Shile may not come to the front: {e}");
        }
        let sent = SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&raw const data) as isize),
            SMTO_ABORTIFHUNG,
            ANSWER_MS,
            Some(&raw mut answer),
        );
        sent.0 != 0 && answer == MARK
    }
}

/// Starts the listening window's thread. Without it Shile still runs: later ones start on their
/// own once their patience is over.
fn listen(name: HSTRING, take: Take) {
    if LISTENER.set(take).is_err() {
        log::error!("already listening for later Shiles");
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            if let Err(e) = run_window(&name) {
                log::warn!("later Shiles can't be listened for: {e}");
            }
        });
    if let Err(e) = spawned {
        log::warn!("couldn't start listening for later Shiles: {e}");
    }
}

/// Makes the listening window and answers its messages until the process ends.
fn run_window(name: &HSTRING) -> windows::core::Result<()> {
    // SAFETY: registers a class with a static name and procedure, makes one window of it (never
    // shown) and runs its message loop, all on this thread.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&raw const class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            name,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )?;
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&raw const message);
        }
    }
    Ok(())
}

/// The listening window's messages: a later Shile's is passed on, and answered with [`MARK`] if
/// it was taken.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message != WM_COPYDATA {
        // SAFETY: everything else gets Windows' usual handling.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: for this message Windows points at its own copy of the sender's structure, valid
    // until the message is answered.
    let Some(data) = (unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() }) else {
        return LRESULT(0);
    };
    if data.dwData != MARK || CLOSING.load(Ordering::SeqCst) {
        return LRESULT(0);
    }
    let length = usize::try_from(data.cbData).unwrap_or(0);
    let bytes: &[u8] = if data.lpData.is_null() || length == 0 {
        &[]
    } else {
        // SAFETY: Windows copied `cbData` bytes to `lpData`, valid until the message is answered.
        unsafe { std::slice::from_raw_parts(data.lpData.cast(), length) }
    };
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_ne_bytes(*pair))
        .collect();
    // Never lets a panic out into Windows.
    let taken = std::panic::catch_unwind(|| LISTENER.get().is_some_and(|take| take(&units)));
    match taken {
        Ok(true) => LRESULT(MARK.cast_signed()),
        Ok(false) => LRESULT(0),
        Err(_) => {
            log::error!("a later Shile's message went wrong");
            LRESULT(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_program_is_seen_running_until_its_last_shile_ends() {
        let name = format!("Shile-running-test-{}", std::process::id());
        let name = HSTRING::from(name);
        let closing = open_name(&name).expect("held").0;
        show_running(&name.to_string_lossy());
        drop(closing);
        assert!(matches!(take_name(&name), Ok(None)));
    }

    /// One test for it all: a process listens once.
    #[test]
    fn a_later_one_hands_over_until_the_first_closes() {
        let name = format!("Shile-test-{}", std::process::id());
        let (sender, taken) = mpsc::channel();
        let first = claim(&name, &[1], move |message| {
            sender.send(message.to_vec()).is_ok()
        });
        let Claim::First(first) = first else {
            panic!("nothing else has this name");
        };
        for message in [vec![67, 58, 92, 0], vec![]] {
            assert!(matches!(
                claim(&name, &message, |_| true),
                Claim::HandedOver
            ));
            assert_eq!(taken.recv_timeout(Duration::from_secs(5)), Ok(message));
        }

        // Closing: refused, and the next one takes over once the first has gone.
        stop_listening();
        assert!(!hand_over(&HSTRING::from(&*name), &[67, 0]));
        assert!(matches!(take_name(&HSTRING::from(&*name)), Ok(None)));
        let next = std::thread::spawn({
            let name = name.clone();
            move || matches!(claim(&name, &[], |_| true), Claim::First(_))
        });
        std::thread::sleep(Duration::from_millis(100));
        drop(first);
        assert!(next.join().is_ok_and(|first| first));
        assert!(taken.try_recv().is_err());
    }
}
