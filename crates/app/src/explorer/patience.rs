//! Patience with slow folders (Phase 1 task 14): network shares that are asleep, slow or gone.
//!
//! Folders are always read in the background, so a slow one never freezes the window. This module
//! makes the wait visible and limits it:
//!
//! - When the job being waited for (a listing, re-read, merge or sort) hasn't been heard from for
//!   [`SAY_AFTER`], the view says so ("Connecting to \\nas\mediaâ€¦ 4 s"), counting the seconds.
//! - When it has been silent for [`GIVE_UP_AFTER`], the view stops waiting: the job is cancelled
//!   (it ends whenever Windows lets go of it) and the folder shows as not answering, with what had
//!   arrived kept. F5 tries again.
//!
//! A big folder on a healthy share keeps sending progress, so only silence counts, not total time.
//! The same clock times every listing for the debug log (first rows, finished).

use std::time::{Duration, Instant};

use gpui::{App, Context, Task};
use shile_core::loader::Status;

use super::ExplorerView;
use crate::places::Places;
use crate::strings;

/// How long a job may be silent before the view says it's waiting.
const SAY_AFTER: Duration = Duration::from_secs(1);
/// How long a job may be silent before the view gives up on it. Windows usually reports an
/// unreachable server sooner, with its own reason; this is the backstop for servers that hang.
const GIVE_UP_AFTER: Duration = Duration::from_secs(30);
/// How often a running job is checked on (and the seconds shown are updated).
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// The view's clock for the job it's waiting for.
pub struct Patience {
    /// When the job started.
    started: Instant,
    /// When the job started or last sent something.
    last_heard: Instant,
    /// Checks on the job until it finishes; replaced (and so stopped) when another job starts.
    checker: Option<Task<()>>,
}

impl Patience {
    /// Not waiting for anything yet.
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            started: now,
            last_heard: now,
            checker: None,
        }
    }

    /// Stops checking on the job (the view left its folder for the Home page).
    pub fn stop(&mut self) {
        self.checker = None;
    }
}

impl ExplorerView {
    /// A background job has just started: starts the clock and checks on it until it finishes.
    pub(super) fn job_started(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.patience.started = now;
        self.patience.last_heard = now;
        let generation = self.contents.generation();
        self.patience.checker = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(CHECK_EVERY).await;
                let waiting = view.update(cx, |view, cx| view.check_on_job(generation, cx));
                if !matches!(waiting, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Logs (at debug level) how long the job took to show its first rows and to finish, for
    /// checking the speed targets in docs/PLAN.md §5.6. `had_rows` says whether rows were showing
    /// before the latest result arrived.
    pub(super) fn log_load_timing(&self, had_rows: bool) {
        let ms = self.patience.started.elapsed().as_secs_f64() * 1000.0;
        let dir = self.contents.dir().display();
        let count = self.contents.entries().len();
        if !had_rows && count > 0 && self.contents.status() == &Status::Loading {
            log::debug!("{dir}: first {count} rows after {ms:.1} ms");
        }
        if self.contents.is_settled() {
            log::debug!("{dir}: {count} items ready after {ms:.1} ms");
        }
    }

    /// The job sent something, so it's still alive.
    pub(super) fn job_heard_from(&mut self) {
        self.patience.last_heard = Instant::now();
    }

    /// How long the view has been waiting for its job, once that's long enough to mention.
    pub(crate) fn waiting_for(&self) -> Option<Duration> {
        let quiet = self.patience.last_heard.elapsed() >= SAY_AFTER;
        (quiet && !self.contents.is_settled()).then(|| self.patience.started.elapsed())
    }

    /// What to say while waiting (see [`Self::waiting_for`]): the long form names the place, for the
    /// list; the short one is for the status bar. Network folders are "connecting"; local drives
    /// (a sleeping disk, say) are being waited for.
    pub(crate) fn waiting_message(&self, long: bool, cx: &App) -> Option<String> {
        let seconds = self.waiting_for()?.as_secs();
        let location = &self.folder;
        let network = Places::global(cx).read(cx).is_network(location);
        let place = location.root().to_string();
        Some(match (network, long) {
            (true, true) => strings::connecting_to(&place, seconds),
            (true, false) => strings::connecting(seconds),
            (false, true) => strings::waiting_for_drive(&place, seconds),
            (false, false) => strings::waiting(seconds),
        })
    }

    /// Returns whether to keep checking on job `generation`.
    fn check_on_job(&mut self, generation: u64, cx: &mut Context<Self>) -> bool {
        if self.contents.generation() != generation || self.contents.is_settled() {
            return false;
        }
        let quiet = self.patience.last_heard.elapsed();
        if quiet >= GIVE_UP_AFTER {
            self.give_up(generation, cx);
            return false;
        }
        if quiet >= SAY_AFTER {
            // Redraw the "waiting" message with the new count of seconds.
            cx.notify();
        }
        true
    }

    /// Stops waiting for job `generation`, which has gone silent.
    fn give_up(&mut self, generation: u64, cx: &mut Context<Self>) {
        log::warn!(
            "{} didn't answer for {} s; giving up",
            self.folder.path().display(),
            GIVE_UP_AFTER.as_secs()
        );
        self.loader.cancel();
        if !self.contents.time_out(generation) {
            return;
        }
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        // Changes gathered meanwhile can go in now that nothing is running. Done just after this
        // check, which runs inside the checker that a new job would replace.
        cx.spawn(async move |view, cx| {
            if view
                .update(cx, |view, cx| view.live_after_load(cx))
                .is_err()
            {
                log::debug!("a view closed after giving up on its folder");
            }
        })
        .detach();
        cx.notify();
    }
}
