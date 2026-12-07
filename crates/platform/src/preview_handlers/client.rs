//! Shile's side: [`PreviewHost`] starts the preview helper when a preview is first asked for,
//! passes it Shile's [`Command`]s, and hands its answers to a sink.
//!
//! One thread of its own talks to the helper; another reads its answers. Because the helper's
//! previews sit inside Shile's window, a stuck helper could make that window wait too, so while
//! any preview is open it's asked "still there?" every few seconds, and a helper silent too long
//! ([`STUCK`], or [`STUCK_OPENING`] while a file is being opened, which happens away from Shile's
//! window) is **stopped**. A helper that ends without being let go is reported as
//! [`HostEvent::Lost`]; Shile carries on untouched (S8). A helper with nothing open for a while
//! is let go.

use std::collections::HashSet;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use shile_core::preview_host::protocol::{Command, Reply};
use shile_core::shell_menu::{decode, encode};

use super::HOST_ARGUMENT;
use crate::helper_process::CREATE_NO_WINDOW;

/// A helper silent this long, with something asked of it, is stopped.
pub const STUCK: Duration = Duration::from_secs(6);
/// The same while a file is being opened (away from Shile's window; big documents take time).
pub const STUCK_OPENING: Duration = Duration::from_secs(15);
/// How often an open preview's helper is asked whether it's still answering.
const PING_EVERY: Duration = Duration::from_secs(3);
/// A helper with nothing open for this long is let go.
const IDLE_CLOSE: Duration = Duration::from_secs(60);
/// Pings are numbered from here, apart from Shile's own numbers for previews.
const PING_IDS: u64 = 1 << 62;
/// How often the talking thread looks around while a helper runs.
const TICK: Duration = Duration::from_millis(500);

/// What the sink hears (on a helper thread).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// An answer from the helper.
    Reply(Reply),
    /// The helper ended (crashed, or stopped for being stuck): its previews are gone.
    Lost,
}

/// Where the helper's news goes.
pub type HostSink = Arc<dyn Fn(HostEvent) + Send + Sync>;

/// The preview helper, started when needed.
pub struct PreviewHost {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    sink: HostSink,
}

#[derive(Default)]
struct State {
    /// Commands not sent yet.
    outbox: Vec<Command>,
    /// Questions sent and not answered: id, whether it opens a file, when sent.
    waiting: Vec<(u64, bool, Instant)>,
    /// When the helper last said anything.
    heard_at: Option<Instant>,
    /// Helpers whose output has ended, by number.
    ended: Vec<u64>,
    quitting: bool,
}

impl PreviewHost {
    /// Starts the talking thread; the helper itself starts with the first preview.
    pub fn start(sink: HostSink) -> std::io::Result<Self> {
        Self::start_from(std::env::current_exe()?, sink)
    }

    /// The same with `exe --preview-host` as the helper.
    pub fn start_from(exe: PathBuf, sink: HostSink) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            sink,
        });
        let talker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("preview-host".into())
            .spawn(move || Talker::new(talker, exe).run())?;
        Ok(Self { shared })
    }

    /// Sends `commands`, in order.
    pub fn send(&self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        self.shared.state.lock().outbox.extend(commands);
        self.shared.wake.notify_all();
    }
}

impl Drop for PreviewHost {
    fn drop(&mut self) {
        self.shared.state.lock().quitting = true;
        self.shared.wake.notify_all();
    }
}

struct Helper {
    child: Child,
    input: ChildStdin,
    number: u64,
}

/// The thread that talks to the helper.
struct Talker {
    shared: Arc<Shared>,
    exe: PathBuf,
    helper: Option<Helper>,
    started: u64,
    /// Slots open in the helper.
    open: HashSet<u64>,
    last_ping: u64,
    pinged_at: Instant,
    busy_at: Instant,
}

/// What the talking thread does next (decided under the lock, done without it).
enum Step {
    Send(Vec<Command>),
    StopStuck,
    LetGo,
    Lost,
    Quit,
}

impl Talker {
    fn new(shared: Arc<Shared>, exe: PathBuf) -> Self {
        Self {
            shared,
            exe,
            helper: None,
            started: 0,
            open: HashSet::new(),
            last_ping: 0,
            pinged_at: Instant::now(),
            busy_at: Instant::now(),
        }
    }

    fn run(mut self) {
        loop {
            match self.next_step() {
                Step::Send(commands) => self.send(commands),
                Step::StopStuck => {
                    if let Some(helper) = &mut self.helper {
                        log::warn!(
                            "preview helper {} stopped answering; stopping it",
                            helper.child.id()
                        );
                        stop(&mut helper.child);
                        // Its output ending reports it lost.
                    }
                }
                Step::LetGo => {
                    if let Some(helper) = self.helper.take() {
                        // Closing its input lets it close its previews and quit by itself.
                        drop(helper.input);
                    }
                }
                Step::Lost => (self.shared.sink)(HostEvent::Lost),
                Step::Quit => {
                    if let Some(mut helper) = self.helper.take() {
                        stop(&mut helper.child);
                    }
                    return;
                }
            }
        }
    }

    fn next_step(&mut self) -> Step {
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state.lock();
        loop {
            if state.quitting {
                return Step::Quit;
            }
            let now = Instant::now();
            for number in std::mem::take(&mut state.ended) {
                if self.helper.as_ref().is_some_and(|h| h.number == number) {
                    if let Some(mut helper) = self.helper.take() {
                        stop(&mut helper.child);
                    }
                    state.waiting.clear();
                    let had_open = !std::mem::take(&mut self.open).is_empty();
                    if had_open {
                        return Step::Lost;
                    }
                }
            }
            if !state.outbox.is_empty() {
                self.busy_at = now;
                return Step::Send(std::mem::take(&mut state.outbox));
            }
            let Some(_) = &self.helper else {
                shared.wake.wait(&mut state);
                continue;
            };
            if let Some(&(_, _, oldest)) = state.waiting.first() {
                let opening = state.waiting.iter().any(|&(_, opens, _)| opens);
                let limit = if opening { STUCK_OPENING } else { STUCK };
                let since = state.heard_at.map_or(oldest, |heard| heard.max(oldest));
                if now.duration_since(since) > limit {
                    state.waiting.clear();
                    return Step::StopStuck;
                }
            }
            if !self.open.is_empty() {
                self.busy_at = now;
                if state.waiting.is_empty() && now.duration_since(self.pinged_at) >= PING_EVERY {
                    self.last_ping += 1;
                    let id = PING_IDS + self.last_ping;
                    return Step::Send(vec![Command::Ping { id }]);
                }
            } else if state.waiting.is_empty() && now.duration_since(self.busy_at) > IDLE_CLOSE {
                return Step::LetGo;
            }
            shared.wake.wait_for(&mut state, TICK);
        }
    }

    fn send(&mut self, commands: Vec<Command>) {
        // Only a new preview is worth starting a helper for.
        if self.helper.is_none() {
            if !commands.iter().any(|c| matches!(c, Command::Show { .. })) {
                return;
            }
            self.start_helper();
        }
        let Some(helper) = &mut self.helper else {
            // It couldn't start: say so, so the previews don't wait for it.
            if commands.iter().any(|c| matches!(c, Command::Show { .. })) {
                (self.shared.sink)(HostEvent::Lost);
            }
            return;
        };
        let now = Instant::now();
        let mut asked = Vec::new();
        for command in &commands {
            match command {
                Command::Show { slot, id, .. } => {
                    self.open.insert(*slot);
                    asked.push((*id, true, now));
                }
                Command::Close { slot } => {
                    self.open.remove(slot);
                }
                Command::Ping { id } => {
                    self.pinged_at = now;
                    asked.push((*id, false, now));
                }
                Command::Place { .. } => {}
            }
            let written = encode(command)
                .map_err(std::io::Error::other)
                .and_then(|line| writeln!(helper.input, "{line}"));
            if let Err(e) = written {
                // It has ended; its output ending says so.
                log::debug!("couldn't send to the preview helper: {e}");
                break;
            }
        }
        if let Err(e) = helper.input.flush() {
            log::debug!("couldn't send to the preview helper: {e}");
        }
        self.shared.state.lock().waiting.extend(asked);
    }

    fn start_helper(&mut self) {
        self.started += 1;
        match start(&self.exe, self.started, Arc::clone(&self.shared)) {
            Ok((child, input)) => {
                self.shared.state.lock().heard_at = None;
                self.helper = Some(Helper {
                    child,
                    input,
                    number: self.started,
                });
            }
            Err(e) => log::warn!("couldn't start a preview helper: {e}"),
        }
    }
}

/// Starts helper number `number`, with threads reading its answers and its log.
fn start(exe: &PathBuf, number: u64, shared: Arc<Shared>) -> std::io::Result<(Child, ChildStdin)> {
    let mut child = std::process::Command::new(exe)
        .arg(HOST_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let (Some(input), Some(output), Some(log)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        stop(&mut child);
        return Err(std::io::Error::other("no line to the helper"));
    };
    let pid = child.id();
    let reader = std::thread::Builder::new()
        .name("preview-helper-out".into())
        .spawn(move || read_answers(output, number, pid, &shared));
    let logger = std::thread::Builder::new()
        .name("preview-helper-log".into())
        .spawn(move || {
            for line in BufReader::new(log).lines() {
                let Ok(line) = line else { break };
                log::info!("preview helper {pid}: {line}");
            }
        });
    if let Err(e) = reader.and(logger) {
        stop(&mut child);
        return Err(e);
    }
    Ok((child, input))
}

/// Reads helper `number`'s answers until its output ends, then says so.
fn read_answers(output: ChildStdout, number: u64, pid: u32, shared: &Shared) {
    for line in BufReader::new(output).lines() {
        let Ok(line) = line else { break };
        let reply = match decode::<Reply>(&line) {
            Ok(reply) => reply,
            Err(e) => {
                log::warn!("preview helper {pid} said something unreadable ({e}); stopping it");
                break;
            }
        };
        {
            let mut state = shared.state.lock();
            state.heard_at = Some(Instant::now());
            if let Reply::Shown { id } | Reply::Failed { id, .. } | Reply::Pong { id } = &reply {
                state.waiting.retain(|(asked, _, _)| asked != id);
            }
        }
        shared.wake.notify_all();
        (shared.sink)(HostEvent::Reply(reply));
    }
    shared.state.lock().ended.push(number);
    shared.wake.notify_all();
}

fn stop(child: &mut Child) {
    if let Err(e) = child.kill() {
        log::debug!("couldn't stop a preview helper: {e}");
    }
}
