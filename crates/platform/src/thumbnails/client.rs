//! Shile's side: [`ThumbnailWorker`] keeps thumbnails in memory and gets missing ones from a
//! thumbnail helper process, started when first needed.
//!
//! One thread of its own talks to the helper: it starts it, sends requests in
//! [`ThumbQueue`]'s order (newest first, a few at a time), and stops it after a quiet minute
//! (Windows' add-ons can hold a lot of memory). Another thread per helper reads its answers into
//! the cache and hands each to the sink.
//!
//! A helper that **crashes** (its output ends), **hangs** (a request unanswered for
//! [`OVERDUE`]: it's stopped) or **says something garbled** is dropped; the files it was working
//! on are tried again alone in a new helper, and a file that takes two helpers down gets no
//! thumbnail ([`shile_core::thumbnails::queue`]). Shile itself carries on untouched (S8).

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use shile_core::exact_path::ExactPath;
use shile_core::shell_menu::encode;
use shile_core::thumbnails::cache::{Cached, DEFAULT_BUDGET, ThumbCache};
use shile_core::thumbnails::protocol::{Reply, ThumbRequest, read_reply};
use shile_core::thumbnails::queue::ThumbQueue;
use shile_core::thumbnails::{ThumbKey, Thumbnail};

use super::{HOST_ARGUMENT, PARALLEL};
use crate::helper_process::CREATE_NO_WINDOW;

/// A request unanswered this long means the helper is stuck: it's stopped.
pub const OVERDUE: Duration = Duration::from_secs(15);
/// A helper with nothing to do for this long is let go.
const IDLE_CLOSE: Duration = Duration::from_secs(60);
/// After a helper couldn't be started, wait this long before trying again.
const START_RETRY: Duration = Duration::from_secs(30);
/// How often the talking thread looks for overdue requests while any are out.
const TICK: Duration = Duration::from_secs(1);
/// The helper runs below Shile's priority, so making thumbnails never slows the window.
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Where finished thumbnails go (on a helper thread): the key and the thumbnail (`None`: the
/// file has none). It's in the cache by then.
pub type ThumbSink = Arc<dyn Fn(&ThumbKey, &Cached) + Send + Sync>;

/// Thumbnails in memory, and the helper that makes missing ones.
pub struct ThumbnailWorker {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    sink: ThumbSink,
}

struct State {
    queue: ThumbQueue,
    cache: ThumbCache,
    /// Helpers whose output has ended, by number.
    ended: Vec<u64>,
    quitting: bool,
}

impl ThumbnailWorker {
    /// Starts a worker whose helper is Shile itself (`shile.exe --thumb-host`). The thread is
    /// called `name`.
    pub fn start(name: &str, sink: ThumbSink) -> std::io::Result<Self> {
        Self::start_from(std::env::current_exe()?, name, DEFAULT_BUDGET, sink)
    }

    /// Starts a worker whose helper is `exe --thumb-host`, keeping up to `budget` bytes of
    /// thumbnails in memory.
    pub fn start_from(
        exe: PathBuf,
        name: &str,
        budget: usize,
        sink: ThumbSink,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                queue: ThumbQueue::new(PARALLEL),
                cache: ThumbCache::new(budget),
                ended: Vec::new(),
                quitting: false,
            }),
            wake: Condvar::new(),
            sink,
        });
        let talker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || Talker::new(talker, exe).run())?;
        Ok(Self { shared })
    }

    /// The thumbnail for `key` if it's been made: `Some(None)` means the file has none.
    pub fn cached(&self, key: &ThumbKey) -> Option<Cached> {
        self.shared.state.lock().cache.get(key)
    }

    /// Another size of the same file to show while `key`'s is made, if any is in memory.
    pub fn nearest(&self, key: &ThumbKey) -> Option<Arc<Thumbnail>> {
        self.shared.state.lock().cache.nearest(key)
    }

    /// Asks for `key`'s thumbnail, ahead of everything waiting; it goes to the sink when made.
    /// Nothing happens if it's already in memory (see [`Self::cached`]) or on its way.
    pub fn request(&self, key: ThumbKey) {
        let mut state = self.shared.state.lock();
        if state.cache.get(&key).is_some() {
            return;
        }
        state.queue.ask(key);
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Forgets every thumbnail made and every request still waiting, to give the memory back.
    pub fn forget_all(&self) {
        let mut state = self.shared.state.lock();
        state.queue.forget_waiting();
        state.cache.clear();
    }

    /// Drops every request still waiting (the folder changed). Those being made finish.
    pub fn forget_waiting(&self) {
        self.shared.state.lock().queue.forget_waiting();
    }
}

impl Drop for ThumbnailWorker {
    fn drop(&mut self) {
        self.shared.state.lock().quitting = true;
        self.shared.wake.notify_all();
    }
}

/// A running helper.
struct Helper {
    child: Child,
    input: ChildStdin,
    /// Its number, to match the end of its output to it.
    number: u64,
    /// It was stopped for being stuck; waiting for its output to end.
    stopped: bool,
}

/// What the talking thread does next (decided under the lock, done without it).
enum Step {
    Start,
    Send(Vec<(u64, ThumbKey)>),
    /// Files given up on: tell the sink.
    GiveUp(Vec<ThumbKey>),
    StopStuck,
    LetGo,
    Quit,
}

/// The thread that talks to the helper.
struct Talker {
    shared: Arc<Shared>,
    exe: PathBuf,
    helper: Option<Helper>,
    started: u64,
    busy_at: Instant,
    start_after: Option<Instant>,
}

impl Talker {
    fn new(shared: Arc<Shared>, exe: PathBuf) -> Self {
        Self {
            shared,
            exe,
            helper: None,
            started: 0,
            busy_at: Instant::now(),
            start_after: None,
        }
    }

    fn run(mut self) {
        loop {
            match self.next_step() {
                Step::Start => self.start_helper(),
                Step::Send(requests) => self.send(requests),
                Step::GiveUp(keys) => {
                    for key in &keys {
                        (self.shared.sink)(key, &None);
                    }
                }
                Step::StopStuck => {
                    if let Some(helper) = &mut self.helper {
                        log::warn!(
                            "thumbnail helper {} stopped answering; stopping it",
                            helper.child.id()
                        );
                        helper.stopped = true;
                        stop(&mut helper.child);
                    }
                }
                Step::LetGo => {
                    // Closing its input lets it quit by itself.
                    self.helper = None;
                }
                Step::Quit => {
                    if let Some(mut helper) = self.helper.take() {
                        stop(&mut helper.child);
                    }
                    return;
                }
            }
        }
    }

    /// Waits until there's something to do.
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
                    let given_up = state.queue.helper_lost();
                    if !given_up.is_empty() {
                        for key in &given_up {
                            log::warn!("no thumbnail for {:?}: it stops the helper", key.file.path);
                            state.cache.put(key.clone(), None);
                        }
                        return Step::GiveUp(given_up);
                    }
                }
            }
            if !state.queue.is_idle() {
                self.busy_at = now;
            }
            match &self.helper {
                Some(helper) => {
                    if !helper.stopped && state.queue.overdue(now, OVERDUE) {
                        return Step::StopStuck;
                    }
                    if !helper.stopped {
                        let mut requests = Vec::new();
                        while let Some(request) = state.queue.next(now) {
                            requests.push(request);
                        }
                        if !requests.is_empty() {
                            return Step::Send(requests);
                        }
                    }
                    if state.queue.is_idle() && now.duration_since(self.busy_at) > IDLE_CLOSE {
                        return Step::LetGo;
                    }
                    shared.wake.wait_for(&mut state, TICK);
                }
                None if state.queue.is_idle() => shared.wake.wait(&mut state),
                None => match self.start_after {
                    Some(at) if at > now => {
                        shared.wake.wait_for(&mut state, at - now);
                    }
                    _ => return Step::Start,
                },
            }
        }
    }

    fn start_helper(&mut self) {
        self.started += 1;
        match start(&self.exe, self.started, Arc::clone(&self.shared)) {
            Ok((child, input)) => {
                self.start_after = None;
                self.helper = Some(Helper {
                    child,
                    input,
                    number: self.started,
                    stopped: false,
                });
            }
            Err(e) => {
                log::warn!("couldn't start a thumbnail helper: {e}");
                self.start_after = Some(Instant::now() + START_RETRY);
            }
        }
    }

    fn send(&mut self, requests: Vec<(u64, ThumbKey)>) {
        let Some(helper) = &mut self.helper else {
            return;
        };
        for (id, key) in requests {
            let request = ThumbRequest {
                id,
                path: ExactPath::new(&key.file.path),
                size: key.size,
            };
            let written = encode(&request)
                .map_err(std::io::Error::other)
                .and_then(|line| writeln!(helper.input, "{line}"));
            if let Err(e) = written {
                // It has ended; its output ending says so and its requests are tried again.
                log::debug!("couldn't send a thumbnail request: {e}");
                return;
            }
        }
        if let Err(e) = helper.input.flush() {
            log::debug!("couldn't send thumbnail requests: {e}");
        }
    }
}

/// Starts helper number `number`, with threads reading its answers and its log.
fn start(exe: &PathBuf, number: u64, shared: Arc<Shared>) -> std::io::Result<(Child, ChildStdin)> {
    let mut child = Command::new(exe)
        .arg(HOST_ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()?;
    let (Some(input), Some(output), Some(log)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        stop(&mut child);
        return Err(std::io::Error::other("no line to the helper"));
    };
    let pid = child.id();
    let reader = std::thread::Builder::new()
        .name("thumb-helper-out".into())
        .spawn(move || read_answers(output, number, pid, &shared));
    let logger = std::thread::Builder::new()
        .name("thumb-helper-log".into())
        .spawn(move || {
            for line in BufReader::new(log).lines() {
                let Ok(line) = line else { break };
                log::info!("thumbnail helper {pid}: {line}");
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
    let mut input = BufReader::with_capacity(256 * 1024, output);
    loop {
        let (id, thumb) = match read_reply(&mut input) {
            Ok(Some(Reply::Ready)) => continue,
            Ok(Some(Reply::Picture { id, thumb })) => (id, Some(Arc::new(thumb))),
            Ok(Some(Reply::Nothing { id })) => (id, None),
            Ok(None) => break,
            Err(e) => {
                log::warn!("thumbnail helper {pid}: {e}; stopping it");
                break;
            }
        };
        let key = {
            let mut state = shared.state.lock();
            let Some(key) = state.queue.answered(id) else {
                continue;
            };
            state.cache.put(key.clone(), thumb.clone());
            key
        };
        shared.wake.notify_all();
        (shared.sink)(&key, &thumb);
    }
    shared.state.lock().ended.push(number);
    shared.wake.notify_all();
}

fn stop(child: &mut Child) {
    if let Err(e) = child.kill() {
        log::debug!("couldn't stop a thumbnail helper: {e}");
    }
}
