//! Shile's side: starting menu helpers, keeping a spare one ready, and asking one for a menu.
//!
//! A helper takes a moment to start, so one is kept waiting ([`warm_up`]); each menu uses the
//! spare and a new spare starts straight away. A spare also loads Windows' add-ons while it waits
//! ([`SPARE_ARGUMENT`]); a helper started because no spare was ready skips that, as the menu is
//! wanted at once. [`show`] blocks until the menu closes (call it on
//! a helper thread). The helper must show the menu within [`SILENCE_LIMIT`], and while it's open
//! say so every second ([`HostMessage::Alive`]): if it falls silent that long (an add-on hung
//! it), it's stopped and Shile says so. A helper that crashes just ends the conversation.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::windows::process::CommandExt as _;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use parking_lot::Mutex;
use shile_core::shell_menu::{Choice, HostMessage, MenuRequest, decode, encode};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// What Shile passes to its own exe to make it a menu helper.
pub const HOST_ARGUMENT: &str = "--shell-host";
/// Passed after [`HOST_ARGUMENT`] to a spare: it has time to load Windows' add-ons first.
pub(super) const SPARE_ARGUMENT: &str = "--spare";

/// A helper must be ready within this long of starting.
const READY_WITHIN: Duration = Duration::from_secs(10);
/// And show the menu within this long of being asked, and never fall silent this long while
/// it's open.
const SILENCE_LIMIT: Duration = Duration::from_secs(10);

/// Why a menu couldn't be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuError {
    /// The helper couldn't be started (the details, for the log).
    Start(String),
    /// The helper stopped answering (an add-on hung it); it was stopped.
    NotAnswering,
    /// The helper ended before saying what was picked (it crashed).
    Ended,
    /// The helper couldn't make the menu (the items are gone, say), with Windows' reason.
    Failed(String),
    /// The helper said something out of turn (the details, for the log); it was stopped.
    Muddled(String),
}

/// The spare helper, started ahead of need.
static SPARE: Mutex<Option<Helper>> = Mutex::new(None);

/// A running helper and the line to it.
struct Helper {
    child: Child,
    input: ChildStdin,
    /// Its messages, read on a thread of their own.
    messages: Receiver<HostMessage>,
    /// It said it's ready.
    ready: bool,
}

impl Helper {
    /// Starts a helper; a `spare` one loads Windows' add-ons before it says it's ready.
    fn start(spare: bool) -> Result<Self, MenuError> {
        let exe = std::env::current_exe().map_err(|e| MenuError::Start(e.to_string()))?;
        let mut command = Command::new(exe);
        command.arg(HOST_ARGUMENT);
        if spare {
            command.arg(SPARE_ARGUMENT);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(crate::helper_process::CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| MenuError::Start(e.to_string()))?;
        let (Some(input), Some(output), Some(log)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(MenuError::Start("no line to the helper".into()));
        };
        let (send, messages) = mpsc::channel();
        let pid = child.id();
        let reader = std::thread::Builder::new()
            .name("menu-helper-out".into())
            .spawn(move || {
                for line in BufReader::new(output).lines() {
                    let Ok(line) = line else { break };
                    match decode::<HostMessage>(&line) {
                        Ok(message) => {
                            if send.send(message).is_err() {
                                break;
                            }
                        }
                        Err(e) => log::warn!("menu helper {pid} said something odd: {e}"),
                    }
                }
            });
        let logger = std::thread::Builder::new()
            .name("menu-helper-log".into())
            .spawn(move || {
                for line in BufReader::new(log).lines() {
                    let Ok(line) = line else { break };
                    log::info!("menu helper {pid}: {line}");
                }
            });
        if let Err(e) = reader.and(logger) {
            stop(&mut child);
            return Err(MenuError::Start(e.to_string()));
        }
        Ok(Self {
            child,
            input,
            messages,
            ready: false,
        })
    }

    /// Waits (up to `within`) for it to say it's ready.
    fn wait_ready(&mut self, within: Duration) -> Result<(), MenuError> {
        if self.ready {
            return Ok(());
        }
        match self.messages.recv_timeout(within) {
            Ok(HostMessage::Ready) => {
                self.ready = true;
                Ok(())
            }
            Ok(HostMessage::Failed(e)) => Err(MenuError::Start(e)),
            Ok(other) => Err(MenuError::Start(format!("said {other:?} first"))),
            Err(RecvTimeoutError::Timeout) => {
                stop(&mut self.child);
                Err(MenuError::Start("it didn't get ready".into()))
            }
            Err(RecvTimeoutError::Disconnected) => Err(MenuError::Ended),
        }
    }

    /// Whether it's still running.
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

/// Whether a spare is wanted: not while Shile runs with no window.
static SPARE_WANTED: AtomicBool = AtomicBool::new(true);

/// Lets the spare helper go, until [`warm_up`] is called again (Shile has no window, so nobody can
/// ask for a menu, and Windows' add-ons hold a good deal of memory).
pub fn let_spare_go() {
    SPARE_WANTED.store(false, Ordering::SeqCst);
    // Its input closes, and it quits by itself.
    drop(SPARE.lock().take());
}

/// Starts the spare helper if there isn't one, on a thread of its own (returns at once).
pub fn warm_up() {
    SPARE_WANTED.store(true, Ordering::SeqCst);
    let started = std::thread::Builder::new()
        .name("menu-helper-start".into())
        .spawn(keep_spare);
    if let Err(e) = started {
        log::warn!("couldn't start a menu helper: {e}");
    }
}

/// Makes sure a spare helper is running (blocks while one starts).
fn keep_spare() {
    if SPARE.lock().as_mut().is_some_and(Helper::alive) {
        return;
    }
    match Helper::start(true) {
        Ok(helper) => {
            let mut spare = SPARE.lock();
            if !SPARE_WANTED.load(Ordering::SeqCst) || spare.as_mut().is_some_and(Helper::alive) {
                // The last window closed, or another started meanwhile; this one isn't needed (its input closes and it quits).
                return;
            }
            *spare = Some(helper);
        }
        Err(e) => log::warn!("couldn't start a menu helper: {e:?}"),
    }
}

/// Shows the menu `request` asks for and waits until it closes. Blocks: call it on a helper
/// thread. Starts the next spare helper meanwhile.
pub fn show(request: &MenuRequest) -> Result<Choice, MenuError> {
    let line = encode(request).map_err(MenuError::Muddled)?;
    let mut helper = ready_helper()?;
    warm_up();
    // Shile is in front (the user just clicked in it): let the helper bring its menu to the
    // front, as a menu must be.
    // SAFETY: plain call with the helper's process id.
    if let Err(e) = unsafe { AllowSetForegroundWindow(helper.child.id()) } {
        log::debug!("couldn't let the menu helper come to the front: {e}");
    }
    writeln!(helper.input, "{line}")
        .and_then(|()| helper.input.flush())
        .map_err(|_closed| MenuError::Ended)?;
    // The menu stays as long as the user leaves it open, as long as the helper keeps answering.
    // Dropping `helper` afterwards closes its input; it carries on alone until its work is done.
    let mut shown = false;
    loop {
        let heard = helper.messages.recv_timeout(SILENCE_LIMIT);
        match heard {
            Ok(HostMessage::Shown) if !shown => shown = true,
            Ok(HostMessage::Alive) if shown => {}
            Ok(HostMessage::Chose(choice)) if shown => return Ok(choice),
            Ok(HostMessage::Failed(e)) => return Err(MenuError::Failed(e)),
            Ok(other) => {
                stop(&mut helper.child);
                return Err(MenuError::Muddled(format!("{other:?}")));
            }
            Err(RecvTimeoutError::Timeout) => {
                log::warn!(
                    "menu helper {} stopped answering; stopping it",
                    helper.child.id()
                );
                stop(&mut helper.child);
                return Err(MenuError::NotAnswering);
            }
            Err(RecvTimeoutError::Disconnected) => return Err(MenuError::Ended),
        }
    }
}

/// The spare helper once ready, or a new one if there's no live spare.
fn ready_helper() -> Result<Helper, MenuError> {
    let spare = SPARE.lock().take();
    if let Some(mut helper) = spare
        && helper.alive()
        && helper.wait_ready(READY_WITHIN).is_ok()
    {
        return Ok(helper);
    }
    let mut helper = Helper::start(false)?;
    helper.wait_ready(READY_WITHIN)?;
    Ok(helper)
}

fn stop(child: &mut Child) {
    if let Err(e) = child.kill() {
        log::debug!("couldn't stop a menu helper: {e}");
    }
}
