//! The operations panel (Phase 3 task 8; owner picked design **O2**, cards in the window's
//! bottom-right corner): every change that runs goes through here.
//!
//! - **Queues** ([`shile_core::file_ops::queue`]): copies and moves to the same drive go one at a
//!   time; any operation waits while an earlier one touches some of the same items; everything
//!   else runs alongside, each on a thread of its own.
//! - **Its turn first, then the plan**: an operation takes its place in line from the request
//!   ([`reserve`]) and is planned only once its turn comes, so the "name already exists"
//!   question is asked about the folder as it is then, not as it was before the work ahead of
//!   it. Then it runs ([`run`]) or steps out of line ([`release`]).
//! - **Cards** ([`cards`]): an operation still going (or waiting) after a moment gets a card,
//!   with its progress, speed and time left ([`shile_core::file_ops::pace`]), pause and cancel.
//!   Quick ones never show, and say what they have to through the usual notices.
//! - **Endings** ([`ending`]): a card that finishes with everything done goes away; one that
//!   didn't do everything (or was stopped) stays, saying exactly what was and wasn't done, with a
//!   button to try the rest again, until dismissed. Its window then shows no notice about it.
//! - [`checking`]: what a card says once the copies were checked against their originals (a
//!   setting; the checking itself follows the copying, on the same thread and card).
//! - [`controls`]: the cards' buttons (pause, cancel, dismiss, try again), and stopping
//!   everything when Shile quits.
//! - [`alone`]: work with a card but nothing for the engine to do.
//! - [`tracker`]: a running operation's link to the engine (counts, pause, stop).
//!
//! Every window shows the same cards (operations are app-wide, like the undo history); each
//! window can hide them, until another card appears.

mod alone;
pub mod cards;
mod checking;
mod controls;
pub mod ending;
mod tracker;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use gpui::{App, AppContext as _, Context, Entity, Global};
use shile_core::file_ops::pace::{self, Speed};
use shile_core::file_ops::queue::{self, Queues, Waits};
use shile_core::file_ops::{Checked, Kind, Outcome, Plan, Progress, Report, Request};
use shile_core::fs::FsError;
use shile_core::measure::Measured;
use shile_platform::WindowsFs;
use shile_platform::file_ops::Engine;
use shile_platform::window_frame::WindowId;

use crate::file_ops::notices;
use crate::strings::operations as text;
pub use alone::run_alone;
pub use controls::{cancel, dismiss, retry, set_paused};
pub use ending::Ending;
pub use tracker::{AlreadyCounted, Counts, Tracker};

/// How long an operation goes before it gets a card.
const SHOW_AFTER: Duration = Duration::from_secs(1);
/// How often the cards' numbers are brought up to date.
const TICK: Duration = Duration::from_millis(250);

/// An operation's number, unique while the app runs.
pub type OpId = u64;

/// How a running operation ended.
pub enum Queued {
    /// It ran. `shown`: it had a card (the card says what went wrong, if anything). `checked`: how
    /// checking the copies went, if they were to be.
    Ran {
        report: Report,
        checked: Option<Checked>,
        shown: bool,
    },
    /// The engine couldn't run it.
    EngineGone,
}

/// Where an operation is.
#[derive(Clone, Debug)]
pub enum State {
    /// In line, behind another.
    Waiting,
    /// Its turn has come: being planned, or asking about names already taken.
    Preparing,
    /// Running.
    Running,
    /// Over, and its card stays to say what wasn't done.
    Finished(Box<Ending>),
}

/// One operation the board knows about.
pub struct Op {
    pub id: OpId,
    pub kind: Kind,
    /// What it works on, as a title shows it: “Holiday photos”, or "3 items".
    pub name: String,
    /// The folder the items go into (or, for a removal, are in), in full.
    pub folder: Option<String>,
    /// The drive it works on ("E:"): its card is that drive's.
    pub drive: String,
    pub state: State,
    /// It has a card.
    pub shown: bool,
    /// What it does, once planned.
    plan: Option<Plan>,
    tracker: Arc<Tracker>,
    /// Copies and moves to another drive are measured, so progress is told in bytes.
    measures: bool,
    added: Instant,
    started: Option<Instant>,
    speed: Speed,
    /// The speed is that of checking, no longer of copying.
    speed_of_check: bool,
    /// Told when its turn comes (dropped: it was cancelled while waiting).
    turn: Option<oneshot::Sender<()>>,
    reply: Option<oneshot::Sender<Queued>>,
}

impl Op {
    /// Its counts now.
    pub fn counts(&self) -> Counts {
        self.tracker.counts()
    }

    /// Whether its progress is told in bytes and files (else by Windows' own measure).
    pub fn in_bytes(&self) -> bool {
        self.measures
    }

    /// Bytes per second lately, once known (never while paused).
    pub fn per_second(&self) -> Option<u64> {
        (!self.is_paused())
            .then(|| self.speed.per_second())
            .flatten()
    }

    /// Roughly how long it has left, once known.
    pub fn time_left(&self) -> Option<Duration> {
        let counts = self.counts();
        let total = counts.total?.bytes;
        pace::time_left(total.saturating_sub(counts.bytes), self.per_second()?)
    }

    pub fn is_paused(&self) -> bool {
        self.tracker.is_paused()
    }

    /// The copying is done and its copies are being checked against their originals.
    pub fn is_checking(&self) -> bool {
        self.tracker.is_checking()
    }

    /// Stopping was asked for, and it hasn't stopped yet.
    pub fn is_stopping(&self) -> bool {
        self.tracker.is_cancelled()
    }
}

/// Every operation not finished yet, and the finished ones whose cards stay.
pub struct Board {
    ops: Vec<Op>,
    queues: Queues<OpId>,
    next_id: OpId,
    ticking: bool,
    /// Goes up each time a card appears (a window's "Hide" lasts until then).
    generation: u64,
}

struct BoardGlobal(Entity<Board>);

impl Global for BoardGlobal {}

/// Sets up the empty board, and stops whatever runs when Shile quits.
pub fn init(cx: &mut App) {
    let board = cx.new(|_| Board {
        ops: Vec::new(),
        queues: Queues::default(),
        next_id: 1,
        ticking: false,
        generation: 0,
    });
    cx.set_global(BoardGlobal(board));
    cx.on_app_quit(|cx| {
        controls::stop_all(cx);
        async {}
    })
    .detach();
}

/// The app's board, to observe or read.
pub fn board(cx: &App) -> Entity<Board> {
    cx.global::<BoardGlobal>().0.clone()
}

impl Board {
    /// The operations with cards, in the order they were asked for.
    pub fn shown(&self) -> impl Iterator<Item = &Op> {
        self.ops.iter().filter(|op| op.shown)
    }

    /// Why the operation `id` waits, if it does.
    pub fn waits_for(&self, id: OpId) -> Option<Waits<OpId>> {
        self.queues.waits_for(&id)
    }

    /// The operation `id`.
    pub fn op(&self, id: OpId) -> Option<&Op> {
        self.ops.iter().find(|op| op.id == id)
    }

    /// Whether any operation, waiting or running, works on drive `letter` (its items come from
    /// or go to it): the drive isn't ejected meanwhile.
    pub fn uses_drive(&self, letter: char) -> bool {
        self.queues
            .uses_drive(&format!("{}:", letter.to_ascii_uppercase()))
    }

    /// Whether any operation is still waiting or running.
    pub fn is_busy(&self) -> bool {
        self.ops
            .iter()
            .any(|op| !matches!(op.state, State::Finished(_)))
    }

    /// Whether a card says that something wasn't done, other than because the user stopped it.
    pub fn tells_of_trouble(&self) -> bool {
        self.shown()
            .any(|op| matches!(&op.state, State::Finished(end) if !end.stopped))
    }

    /// Goes up each time a card appears.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// For the status bar: how many cards show running, waiting and finished operations, and
    /// how far the running ones have got together (once known). `None` when no card shows.
    pub fn summary(&self) -> Option<(usize, usize, usize, Option<f64>)> {
        let (mut running, mut waiting, mut finished) = (0, 0, 0);
        let (mut done, mut total) = (0u64, 0u64);
        for op in self.shown() {
            match op.state {
                State::Waiting => waiting += 1,
                State::Preparing => running += 1,
                State::Running => {
                    running += 1;
                    let counts = op.counts();
                    if let Some(all) = counts.total {
                        done += counts.bytes;
                        total += all.bytes;
                    }
                }
                State::Finished(_) => finished += 1,
            }
        }
        if running + waiting + finished == 0 {
            return None;
        }
        #[expect(clippy::cast_precision_loss, reason = "a progress bar needs no more")]
        let fraction = (total > 0).then(|| done as f64 / total as f64);
        Some((running, waiting, finished, fraction))
    }

    fn position(&self, id: OpId) -> Option<usize> {
        self.ops.iter().position(|op| op.id == id)
    }

    fn op_mut(&mut self, id: OpId) -> Option<&mut Op> {
        self.ops.iter_mut().find(|op| op.id == id)
    }

    /// Brings the cards up to date; says whether anything is still waiting or running.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = Instant::now();
        let mut active = false;
        for op in &mut self.ops {
            if matches!(op.state, State::Finished(_)) {
                continue;
            }
            active = true;
            if !op.shown && now.duration_since(op.added) >= SHOW_AFTER {
                op.shown = true;
                self.generation += 1;
            }
            if let (State::Running, Some(started)) = (&op.state, op.started)
                && !op.tracker.is_paused()
            {
                if op.is_checking() && !op.speed_of_check {
                    op.speed_of_check = true;
                    op.speed.reset();
                }
                op.speed
                    .record(now.duration_since(started), op.tracker.counts().bytes);
            }
        }
        if !active {
            self.ticking = false;
        }
        if self.ops.iter().any(|op| op.shown) {
            cx.notify();
        }
        active
    }
}

/// Puts `request` in line. The answer comes once its turn has come: then plan it, and [`run`]
/// the plan or [`release`] its place. An error means it was cancelled while it waited (nothing
/// changed).
pub fn reserve(request: &Request, cx: &mut App) -> (OpId, oneshot::Receiver<()>) {
    let (queue, folder) = (queue::queue_of(request), request_folder(request));
    add(request, queue, folder, cx)
}

/// [`reserve`], in the drive queue `queue`, its card naming `folder`.
fn add(
    request: &Request,
    queue: Option<String>,
    folder: Option<String>,
    cx: &mut App,
) -> (OpId, oneshot::Receiver<()>) {
    let (turn, answer) = oneshot::channel();
    let entity = board(cx);
    let id = entity.update(cx, |board, _| {
        let id = board.next_id;
        board.next_id += 1;
        board.queues.add(id, queue, queue::touched(request));
        board.ops.push(Op {
            id,
            kind: request.kind(),
            name: request_name(request),
            folder,
            drive: queue::drive_of(request),
            state: State::Waiting,
            shown: false,
            plan: None,
            tracker: Arc::new(Tracker::new()),
            measures: false,
            added: Instant::now(),
            started: None,
            speed: Speed::new(),
            speed_of_check: false,
            turn: Some(turn),
            reply: None,
        });
        id
    });
    pump(&entity, cx);
    (id, answer)
}

/// Work of Shile's own done before an operation is planned, once its turn has come (unpacking an
/// archive, or making one), on a thread of its own. It tells the tracker how far it's got, and stops when told.
/// Gives what has to be kept until the operation is over, or `None` if there's nothing to go on
/// with (it was stopped, or failed and said so its own way).
pub struct Before {
    /// How much there is to do, if that's known yet (else the work tells the tracker).
    pub total: Option<Measured>,
    pub work: Work,
}

/// Does it.
pub type Work = Box<dyn FnOnce(&Tracker) -> Option<Kept> + Send>;

/// Something kept until the operation is over, then dropped on a helper thread.
pub type Kept = Box<dyn Send>;

/// Does the work that comes before the operation `id`, whose turn has come, showing it on its card.
pub fn run_before(id: OpId, before: Before, cx: &mut App) -> oneshot::Receiver<Option<Kept>> {
    let (send, done) = oneshot::channel();
    let tracker = board(cx).update(cx, |board, _| {
        let op = board.op_mut(id)?;
        op.measures = true;
        op.state = State::Running;
        op.started = Some(Instant::now());
        if let Some(total) = before.total {
            op.tracker.set_total(total);
        }
        Some(op.tracker.clone())
    });
    let Some(tracker) = tracker else {
        return done;
    };
    tracker.mark_begun();
    let spawned = std::thread::Builder::new()
        .name("shile-unpack".to_owned())
        .spawn(move || {
            let kept = (before.work)(&tracker);
            tracker.mark_ended();
            // Shile is closing: what was kept is dropped, and so cleared, here.
            drop(send.send(kept));
        });
    if let Err(e) = spawned {
        log::error!("could not start unpacking: {e}");
    }
    done
}

/// The work before the operation `id` is done: it's planned now.
pub fn before_done(id: OpId, cx: &mut App) {
    board(cx).update(cx, |board, cx| {
        if let Some(op) = board.op_mut(id) {
            op.state = State::Preparing;
            cx.notify();
        }
    });
}

/// Runs `plan` (planned once the turn of `id` came) on `engine`. `owner` is the window any
/// question from Windows belongs to. Answers once it's over.
pub fn run(
    id: OpId,
    plan: Plan,
    owner: Option<WindowId>,
    engine: &Engine,
    cx: &mut App,
) -> oneshot::Receiver<Queued> {
    let (reply, answer) = oneshot::channel();
    let entity = board(cx);
    let tracker = entity.update(cx, |board, _| {
        let op = board.op_mut(id)?;
        // What Shile made itself is measured already, and goes by its archive's name.
        if !plan.kind.brings_in() {
            op.measures =
                plan.kind == Kind::Copy || (plan.kind == Kind::Move && crosses_drives(&plan));
            op.name = plan_name(&plan).unwrap_or_else(|| op.name.clone());
        }
        op.plan = Some(plan.clone());
        op.state = State::Running;
        op.started.get_or_insert_with(Instant::now);
        op.reply = Some(reply);
        Some((op.tracker.clone(), op.measures))
    });
    let Some((tracker, measures)) = tracker else {
        return answer;
    };
    tracker.mark_begun();
    let counted = plan.kind.brings_in();
    if measures && !counted {
        let (plan, tracker) = (plan.clone(), tracker.clone());
        let measuring = std::thread::Builder::new()
            .name("shile-measure-op".to_owned())
            .spawn(move || {
                if let Some(total) = pace::size_of(&plan, &WindowsFs, tracker.measure_stop()) {
                    tracker.set_copy_total(total);
                }
            });
        if let Err(e) = measuring {
            log::warn!("could not measure an operation: {e}");
        }
    }
    let (send, ran) = oneshot::channel();
    let ended = tracker.clone();
    let progress: Arc<dyn Progress> = if counted {
        Arc::new(AlreadyCounted(tracker))
    } else {
        tracker
    };
    let check = plan.kind == Kind::Copy && crate::settings::current(cx).check_copies;
    let asked = engine.run(
        plan,
        owner,
        check,
        progress,
        Box::new(move |report, checked| {
            ended.mark_ended();
            if send.send((report, checked)).is_err() {
                log::debug!("an operation ended as Shile closed");
            }
        }),
    );
    cx.spawn(async move |cx| {
        let ran = match asked {
            Ok(()) => ran.await.ok(),
            Err(_) => None,
        };
        cx.update(|cx| finished(&entity, id, ran, cx));
    })
    .detach();
    answer
}

/// Takes the operation `id` out of line without running it (nothing to do, or the user
/// cancelled when asked), letting those behind it start.
pub fn release(id: OpId, cx: &mut App) {
    let entity = board(cx);
    entity.update(cx, |board, cx| {
        board.queues.remove(&id);
        board.ops.retain(|op| op.id != id);
        cx.notify();
    });
    pump(&entity, cx);
}

/// Whether any step moves an item from one drive to another.
fn crosses_drives(plan: &Plan) -> bool {
    plan.steps.iter().any(|s| {
        let (Some(from), Some(to)) = (s.action.source(), s.action.target()) else {
            return false;
        };
        queue::drive_key(from) != queue::drive_key(to)
    })
}

/// “Holiday photos” for one item, "3 items" for several.
fn request_name(request: &Request) -> String {
    let one = |path: &Path| text::quoted(&notices::file_name(path));
    match request {
        Request::Copy { sources: items, .. }
        | Request::Move { sources: items, .. }
        | Request::Recycle { items }
        | Request::Delete { items }
        | Request::SetMark { items, .. }
        | Request::Unblock { items }
        | Request::Shortcuts { items, .. }
        | Request::MoveToNewFolder { sources: items, .. } => match items.as_slice() {
            [item] => one(item),
            _ => text::items(items.len()),
        },
        Request::Rename { item, .. } => one(item),
        Request::Extract { archive, .. } => one(archive),
        Request::Compress { name, .. } => text::quoted(name),
        Request::CopyEach { items } => match items.as_slice() {
            [(item, _)] => one(item),
            _ => text::items(items.len()),
        },
        Request::RenameMany { items } => match items.as_slice() {
            [(item, _)] => one(item),
            _ => text::items(items.len()),
        },
        Request::NewFolder { name, .. } | Request::NewFile { name, .. } => text::quoted(name),
        Request::Restore { items } | Request::Purge { items } => match items.as_slice() {
            [item] => text::quoted(&item.entry.name),
            _ => text::items(items.len()),
        },
    }
}

/// The same, counting only what the plan will really do (skipped items left out).
fn plan_name(plan: &Plan) -> Option<String> {
    let steps: Vec<_> = plan
        .steps
        .iter()
        .filter(|s| s.will_run() && plan.is_item(s))
        .collect();
    match steps.as_slice() {
        [] => None,
        [one] => Some(text::quoted(&notices::item_name(one))),
        _ => Some(text::items(steps.len())),
    }
}

/// The folder the items go into, or (for other changes) the one they're in.
fn request_folder(request: &Request) -> Option<String> {
    let folder = match request {
        Request::Copy { dest, .. }
        | Request::Move { dest, .. }
        | Request::Shortcuts { dest, .. }
        | Request::Extract { dest, .. }
        | Request::Compress { dest, .. } => Some(dest.as_path()),
        Request::CopyEach { items } => {
            shile_core::file_ops::paths::common(items.iter().map(|(_, into)| into.as_path()))
        }
        Request::NewFolder { parent, .. } | Request::NewFile { parent, .. } => {
            Some(parent.as_path())
        }
        Request::Rename { item, .. } => item.parent(),
        Request::RenameMany { items } => items.first().and_then(|(item, _)| item.parent()),
        Request::MoveToNewFolder { parent, name, .. } => {
            return Some(parent.join(name).display().to_string());
        }
        Request::Recycle { items }
        | Request::Delete { items }
        | Request::SetMark { items, .. }
        | Request::Unblock { items } => items.first().and_then(|item| item.parent()),
        // Where they go back to, when that's one folder.
        Request::Restore { items } => {
            let first = items.first().map(|i| i.original_folder.as_path());
            first.filter(|f| {
                items
                    .iter()
                    .all(|i| shile_core::file_ops::paths::same(&i.original_folder, f))
            })
        }
        Request::Purge { .. } => return Some(crate::strings::recycle_bin::TITLE.to_owned()),
    };
    folder.map(|f| f.display().to_string())
}

/// Gives every operation whose turn has come its turn, and keeps the cards ticking.
fn pump(entity: &Entity<Board>, cx: &mut App) {
    let gone = entity.update(cx, |board, _| {
        let mut gone = Vec::new();
        for id in board.queues.start_ready() {
            let Some(op) = board.op_mut(id) else {
                continue;
            };
            op.state = State::Preparing;
            // Whoever asked has gone (its window closed): it steps out of line.
            if op.turn.take().is_none_or(|turn| turn.send(()).is_err()) {
                gone.push(id);
            }
        }
        gone
    });
    for id in gone {
        release(id, cx);
    }
    let start_ticking = entity.update(cx, |board, _| {
        let start = !board.ticking && !board.queues.is_empty();
        board.ticking |= start;
        start
    });
    if start_ticking {
        let entity = entity.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !cx.update(|cx| entity.update(cx, Board::tick)) {
                    break;
                }
            }
        })
        .detach();
    }
}

/// Whether the user stopped `report`'s run before all of it was done (rather than something
/// failing on its own).
fn was_stopped(tracker: &Tracker, report: &Report) -> bool {
    tracker.is_cancelled()
        && report.outcomes.iter().any(|outcome| {
            matches!(
                outcome,
                Outcome::NotStarted
                    | Outcome::Failed {
                        error: FsError::Cancelled
                            | FsError::Interrupted
                            | FsError::PartlyDeleted(_),
                        ..
                    }
            )
        })
}

/// The operation `id` is over (`None`: the engine couldn't run it).
fn finished(
    entity: &Entity<Board>,
    id: OpId,
    ran: Option<(Report, Option<Checked>)>,
    cx: &mut App,
) {
    entity.update(cx, |board, cx| {
        board.queues.remove(&id);
        let Some(n) = board.position(id) else {
            return;
        };
        let op = &mut board.ops[n];
        op.tracker.finish();
        let reply = op.reply.take();
        let (queued, stays) = match (ran, &op.plan) {
            (Some((report, checked)), Some(plan)) => {
                // Copies that don't match always get a card, however quick it all was: it has the
                // button to copy them again.
                op.shown |= checked.as_ref().is_some_and(|c| !c.problems.is_empty());
                let shown = op.shown;
                let all_copied = !notices::has_problem(plan, &report);
                let unsure = checked.as_ref().filter(|c| !c.all_match());
                let stays = shown && (!all_copied || unsure.is_some());
                if stays {
                    let stopped = was_stopped(&op.tracker, &report);
                    let mut end = ending::ending(plan, &report, stopped);
                    if let Some(checked) = &checked {
                        checking::add(&mut end, checked, all_copied);
                    }
                    op.state = State::Finished(Box::new(end));
                }
                let queued = Queued::Ran {
                    report,
                    checked,
                    shown,
                };
                (queued, stays)
            }
            _ => (Queued::EngineGone, false),
        };
        if stays {
            // A card that stays shows again in windows that hid the cards.
            board.generation += 1;
        } else {
            board.ops.remove(n);
        }
        if reply.is_some_and(|reply| reply.send(queued).is_err()) {
            log::debug!("an operation finished with nobody waiting for it");
        }
        cx.notify();
    });
    pump(entity, cx);
}
