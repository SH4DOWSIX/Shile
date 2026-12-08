//! Changing files from the app (Phase 3): one app-wide `FileOps` holds the background worker
//! that does every change ([`Engine`], Windows' own file engine) and the **undo history**, shared
//! by every window, as in Explorer (Ctrl+Z undoes the last change made anywhere in Shile).
//!
//! - [`perform`]: waits for a request's turn in line, then plans and runs it (with a card in
//!   the corner if it takes a moment: [`crate::operations`]), then records it for undo. A name already taken is
//!   left alone, never replaced, unless the caller passes an [`Asker`] ([`asking_in`]: the "name
//!   already exists" question). Then the plan waits for the answers; folders answered "merge" are
//!   opened up on the worker, and any clash inside them is asked about in turn.
//! - [`undo`] / [`redo`]: Ctrl+Z / Ctrl+Y. Nothing else may run alongside them: while a change
//!   is running they say so instead, and while one of them runs new changes are refused, so the
//!   history is always changed in the order things happened. An undo or redo that changed nothing
//!   (its item deleted since, say) drops off the history, so it never blocks older changes.
//!   One still running when Shile quits is stopped and waited for, like any operation ([`stepping`]).
//! - [`ChangedFolders`]: after every change, the folders it touched; folder views that aren't
//!   watched (where Windows won't report changes) read themselves again.
//! - [`tell`]: shows a [`notices::Notice`] in a window; [`notices`] words them. [`tell_anywhere`]: in
//!   the window used last, when the one that asked has closed. With no window open (Shile runs in
//!   the background) the windows come back for a question ([`asking_in`]) and for trouble.
//!
//! The UI thread never touches the disk: planning and running happen on the worker, and answers
//! come back through one-shot channels.

pub mod notices;

use std::path::PathBuf;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, Global, Subscription, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use shile_core::file_ops::{Checked, History, Kind, Plan, Report, Request};
use shile_platform::file_ops::Engine;
use shile_platform::window_frame::WindowId;

use crate::operations::{AlreadyCounted, Before, Tracker};
use crate::strings::file_ops as text;
use crate::windows;
use notices::{Direction, Level, Notice};

/// The app-wide file-operation state.
struct FileOps {
    /// The worker, or `None` if it couldn't be started (then nothing can be changed).
    engine: Option<Engine>,
    history: History,
    /// Operations started and not finished yet.
    running: usize,
    /// The undo or redo that's running.
    stepping: Option<Arc<Tracker>>,
    changed: Entity<ChangedFolders>,
}

impl Global for FileOps {}

/// The folders the last finished change touched (where items went from and to). Folder views
/// observe it.
#[derive(Clone, Default)]
pub struct ChangedFolders {
    folders: Vec<PathBuf>,
}

impl ChangedFolders {
    /// Whether the last change touched `folder`.
    pub fn touched(&self, folder: &std::path::Path) -> bool {
        self.folders
            .iter()
            .any(|f| shile_core::file_ops::paths::same(f, folder))
    }

    /// The folders the last change touched.
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }
}

/// Starts the worker and the empty history.
pub fn init(cx: &mut App) {
    let engine = Engine::start()
        .inspect_err(|e| log::error!("could not start the file-operation worker: {e}"))
        .ok();
    let changed = cx.new(|_| ChangedFolders::default());
    cx.set_global(FileOps {
        engine,
        history: History::default(),
        running: 0,
        stepping: None,
        changed,
    });
}

/// Calls `then` on a view after every finished change, with the folders it touched.
pub fn observe_changes<V: 'static>(
    cx: &mut Context<V>,
    then: impl Fn(&mut V, &ChangedFolders, &mut Context<V>) + 'static,
) -> Subscription {
    let changed = cx.global::<FileOps>().changed.clone();
    cx.observe(&changed, move |view, changed, cx| {
        let changed = changed.read(cx).clone();
        then(view, &changed, cx);
    })
}

/// Whether files are being changed, or are about to be (an undo or redo included): Shile mustn't
/// close by itself now.
pub fn is_busy(cx: &App) -> bool {
    let ops = cx.global::<FileOps>();
    ops.running > 0 || ops.stepping.is_some() || crate::operations::board(cx).read(cx).is_busy()
}

/// Calls `then` on a view whenever [`is_busy`] may have changed.
pub fn observe_busy<V: 'static>(
    cx: &mut Context<V>,
    then: impl Fn(&mut V, &mut Context<V>) + Clone + 'static,
) -> [Subscription; 2] {
    let board = crate::operations::board(cx);
    let on_board = then.clone();
    [
        cx.observe_global::<FileOps>(then),
        cx.observe(&board, move |view, _, cx| on_board(view, cx)),
    ]
}

/// The undo or redo that's running, for quitting to stop and wait for.
pub fn stepping(cx: &App) -> Option<Arc<Tracker>> {
    cx.global::<FileOps>().stepping.clone()
}

/// Says which folders `plan` touched, to every view observing [`observe_changes`].
fn announce(plan: &Plan, cx: &mut App) {
    let mut folders: Vec<PathBuf> = Vec::new();
    // Each step's item before and after (or changed where it is), and any folder a merging move
    // emptied and tidied away.
    let paths = plan
        .steps
        .iter()
        .flat_map(|step| {
            let action = &step.action;
            [action.source(), action.target(), action.in_place()]
        })
        .flatten()
        .chain(plan.tidy.iter().map(PathBuf::as_path));
    for folder in paths.filter_map(std::path::Path::parent) {
        if !folders
            .iter()
            .any(|f| shile_core::file_ops::paths::same(f, folder))
        {
            folders.push(folder.to_path_buf());
        }
    }
    let changed = cx.global::<FileOps>().changed.clone();
    changed.update(cx, |changed, cx| {
        changed.folders = folders;
        cx.notify();
    });
}

/// How a [`perform`] ended.
pub enum Performed {
    /// There was nothing to do (a rename to the same name).
    Nothing,
    /// Nothing could start: every item was blocked when planning (the plan says why).
    Blocked(Plan),
    /// It ran: what was planned and what happened. `on_panel`: it had a card in the operations
    /// panel, which says what went wrong (so no notice repeats it). `checked`: how comparing the
    /// copies with their originals went, if the setting is on.
    Ran {
        plan: Plan,
        report: Report,
        checked: Option<Checked>,
        on_panel: bool,
    },
    /// It couldn't be planned or run at all, and why.
    Unavailable(String),
    /// The user cancelled it when asked about names already taken: nothing changed.
    Cancelled,
}

impl Performed {
    /// What to tell the user, if anything.
    pub fn notice(&self) -> Option<Notice> {
        match self {
            Self::Nothing | Self::Cancelled => None,
            Self::Blocked(plan) => notices::blocked(plan),
            Self::Ran {
                plan,
                report,
                checked,
                on_panel,
            } => match notices::after_run(plan, report) {
                Some(_) if *on_panel => None,
                Some(problem) => Some(problem),
                None => checked.as_ref().and_then(notices::all_match),
            },
            Self::Unavailable(why) => Some(unavailable(why.clone())),
        }
    }
}

/// Asks the user about the clashes in a plan (names already taken): answers with the plan with
/// its clashes answered, or `None` (or nothing at all) to cancel the whole operation.
pub type Asker = Box<dyn FnMut(Plan, &mut App) -> oneshot::Receiver<Option<Plan>>>;

/// An [`Asker`] that shows the "name already exists" question in `window`, or if that has closed
/// meanwhile, in the window used last. With no window to be had, the operation is cancelled.
pub fn asking_in(window: &Window) -> Asker {
    asking_about(Vec::new(), window)
}

/// [`asking_in`], where the items at `wrong` are copies found not to match their originals.
pub fn asking_about(wrong: Vec<PathBuf>, window: &Window) -> Asker {
    let handle = window.window_handle();
    Box::new(move |plan, cx| {
        let (send, answer) = oneshot::channel();
        let handle = if cx.windows().contains(&handle) {
            handle
        } else if let Some(other) = windows::come_back(cx) {
            other.handle
        } else {
            log::debug!("no window to ask a paste's question in");
            return answer;
        };
        let shown = handle.update(cx, |_, window, cx| {
            crate::explorer::clash_question::ask(plan, &wrong, send, window, cx);
        });
        if shown.is_err() {
            log::debug!("a paste's window closed before its question could be asked");
        }
        answer
    })
}

/// Plans `request` and runs it on the worker, then records it for undo; a name already taken is
/// left alone. `owner` is the window any question from Windows belongs to. The answer arrives
/// once it's over; the bookkeeping is done whether or not anyone is still waiting for it.
/// Refused while an undo or redo runs.
pub fn perform(
    request: Request,
    owner: Option<WindowId>,
    cx: &mut App,
) -> oneshot::Receiver<Performed> {
    perform_asking(request, owner, None, cx)
}

/// Why no change may start now (an undo or redo is running, or the worker has gone), if so.
pub fn refusal(cx: &App) -> Option<&'static str> {
    let ops = cx.global::<FileOps>();
    if ops.stepping.is_some() {
        Some(text::BUSY)
    } else if ops.engine.is_none() {
        Some(text::ENGINE_GONE)
    } else {
        None
    }
}

/// [`perform`], asking `ask` about any names already taken before anything is changed.
pub fn perform_asking(
    request: Request,
    owner: Option<WindowId>,
    ask: Option<Asker>,
    cx: &mut App,
) -> oneshot::Receiver<Performed> {
    perform_after(None, request, owner, ask, cx)
}

/// [`perform_asking`], doing the work in `before` first, once the request's turn has come
/// (unpacking what it then brings in). If that comes to nothing, it ends as cancelled.
pub fn perform_after(
    before: Option<Before>,
    request: Request,
    owner: Option<WindowId>,
    ask: Option<Asker>,
    cx: &mut App,
) -> oneshot::Receiver<Performed> {
    let (answer, result) = oneshot::channel();
    if let Some(why) = refusal(cx) {
        if answer.send(Performed::Unavailable(why.to_owned())).is_err() {
            log::debug!("a refused change had nobody waiting for its answer");
        }
        return result;
    }
    let ops = cx.global_mut::<FileOps>();
    let Some(engine) = ops.engine.clone() else {
        return result;
    };
    ops.running += 1;
    cx.spawn(async move |cx| {
        let performed = plan_and_run(&engine, before, request, owner, ask, cx).await;
        cx.update(|cx| {
            let ops = cx.global_mut::<FileOps>();
            ops.running -= 1;
            if let Performed::Ran { plan, report, .. } = &performed {
                ops.history.record(report.record.clone());
                // First, so the lists told next find the tags where the items are now.
                crate::tags::follow(&report.record.changes, cx);
                crate::tray::follow(&report.record.changes, cx);
                announce(plan, cx);
            }
            if cx.windows().is_empty() {
                tell_of_trouble(&performed, cx);
            }
        });
        // Nobody waiting (the view closed): the change is recorded all the same.
        if answer.send(performed).is_err() {}
    })
    .detach();
    result
}

/// Waits for `request`'s turn in line, then plans it (asking about names already taken) and
/// runs it. Planned only at its turn, so the plan sees the folders as the work ahead left them.
async fn plan_and_run(
    engine: &Engine,
    before: Option<Before>,
    request: Request,
    owner: Option<WindowId>,
    ask: Option<Asker>,
    cx: &mut AsyncApp,
) -> Performed {
    let (id, turn) = cx.update(|cx| crate::operations::reserve(&request, cx));
    if turn.await.is_err() {
        // Cancelled while it waited.
        return Performed::Cancelled;
    }
    let Some(before) = before else {
        return run_in_turn(engine, id, request, owner, ask, cx).await;
    };
    let worked = cx.update(|cx| crate::operations::run_before(id, before, cx));
    let Ok(Some(kept)) = worked.await else {
        cx.update(|cx| crate::operations::release(id, cx));
        return Performed::Cancelled;
    };
    cx.update(|cx| crate::operations::before_done(id, cx));
    let performed = run_in_turn(engine, id, request, owner, ask, cx).await;
    // Clearing up may take a moment: never on the window's thread, and done before anyone hears.
    cx.background_executor()
        .spawn(async move { drop(kept) })
        .await;
    performed
}

/// Plans and runs `request`, whose turn (as the operation `id`) has come.
async fn run_in_turn(
    engine: &Engine,
    id: crate::operations::OpId,
    request: Request,
    owner: Option<WindowId>,
    ask: Option<Asker>,
    cx: &mut AsyncApp,
) -> Performed {
    let plan = match prepare(engine, request, ask, cx).await {
        Ok(plan) => plan,
        Err(performed) => {
            cx.update(|cx| crate::operations::release(id, cx));
            return *performed;
        }
    };
    let queued = cx.update(|cx| crate::operations::run(id, plan.clone(), owner, engine, cx));
    match queued.await {
        Ok(crate::operations::Queued::Ran {
            report,
            checked,
            shown,
        }) => Performed::Ran {
            plan,
            report,
            checked,
            on_panel: shown,
        },
        Ok(crate::operations::Queued::EngineGone) | Err(_) => {
            Performed::Unavailable(text::ENGINE_GONE.to_owned())
        }
    }
}

/// Plans `request` and has its clashes answered: the plan to run, or how it ended without
/// running.
async fn prepare(
    engine: &Engine,
    request: Request,
    ask: Option<Asker>,
    cx: &mut AsyncApp,
) -> Result<Plan, Box<Performed>> {
    let (send, planned) = oneshot::channel();
    let asked = engine.plan(
        request,
        Box::new(move |plan| {
            // Nobody waiting any more (the app is closing): nothing to do.
            if send.send(plan).is_err() {}
        }),
    );
    let plan = match (asked, planned.await) {
        (Ok(()), Ok(Ok(plan))) => plan,
        (Ok(()), Ok(Err(e))) => return Err(Box::new(Performed::Unavailable(e.to_string()))),
        _ => {
            return Err(Box::new(Performed::Unavailable(
                text::ENGINE_GONE.to_owned(),
            )));
        }
    };
    if plan.steps.is_empty() {
        return Err(Box::new(Performed::Nothing));
    }
    let plan = match ask {
        Some(ask) => answered(engine, plan, ask, cx).await.map_err(|why| {
            Box::new(match why {
                Unanswered::Cancelled => Performed::Cancelled,
                Unanswered::Busy => Performed::Unavailable(text::BUSY.to_owned()),
                Unanswered::EngineGone => Performed::Unavailable(text::ENGINE_GONE.to_owned()),
            })
        })?,
        None => plan,
    };
    if plan.steps.is_empty() && plan.tidy.is_empty() {
        return Err(Box::new(Performed::Nothing));
    }
    if !plan.has_work() {
        return Err(Box::new(Performed::Blocked(plan)));
    }
    Ok(plan)
}

/// Why the clashes weren't all answered.
enum Unanswered {
    Cancelled,
    /// An undo or redo started while the question was open and is still running.
    Busy,
    EngineGone,
}

/// Asks about `plan`'s clashes until none is left: after each answer, folders answered "merge"
/// are opened up on the worker, which may bring new clashes from inside them.
async fn answered(
    engine: &Engine,
    mut plan: Plan,
    mut ask: Asker,
    cx: &mut AsyncApp,
) -> Result<Plan, Unanswered> {
    while plan.clashes().next().is_some() {
        // While the question is open, Ctrl+Z and Ctrl+Y still work (nothing has changed yet).
        let asked = cx.update(|cx| {
            cx.global_mut::<FileOps>().running -= 1;
            ask(plan.clone(), cx)
        });
        let answer = asked.await;
        let stepping = cx.update(|cx| {
            let ops = cx.global_mut::<FileOps>();
            ops.running += 1;
            ops.stepping.is_some()
        });
        let Ok(Some(answer)) = answer else {
            return Err(Unanswered::Cancelled);
        };
        if stepping {
            return Err(Unanswered::Busy);
        }
        plan = answer;
        if !plan.has_merges() {
            break;
        }
        let (send, merged) = oneshot::channel();
        let reply = Box::new(move |plan| if send.send(plan).is_err() {});
        if engine.merge(plan, reply).is_err() {
            return Err(Unanswered::EngineGone);
        }
        plan = merged.await.map_err(|_gone| Unanswered::EngineGone)?;
    }
    Ok(plan)
}

/// Runs `plan` on the worker straight away (undo and redo, which never run alongside anything);
/// `None` if the worker has gone. `tracker` can stop it, and hears on the worker when it has ended.
async fn run(
    engine: &Engine,
    plan: Plan,
    owner: Option<WindowId>,
    tracker: Arc<Tracker>,
) -> Option<Report> {
    let (send, ran) = oneshot::channel();
    let ending = Arc::clone(&tracker);
    let reply = Box::new(move |report, _| {
        ending.mark_ended();
        if send.send(report).is_err() {}
    });
    let progress = Arc::new(AlreadyCounted(tracker));
    engine.run(plan, owner, false, progress, reply).ok()?;
    ran.await.ok()
}

/// What Ctrl+Z would undo now, for the palette's wording.
pub fn next_undo(cx: &App) -> Option<Kind> {
    cx.global::<FileOps>().history.next_undo().map(|r| r.kind)
}

/// What Ctrl+Y would redo now.
pub fn next_redo(cx: &App) -> Option<Kind> {
    cx.global::<FileOps>().history.next_redo().map(|r| r.kind)
}

/// Ctrl+Z: undoes the newest change, then tells `window` how it went.
pub fn undo(window: &mut Window, cx: &mut App) {
    step(Direction::Undo, window, cx);
}

/// Ctrl+Y: does the newest undone change again, then tells `window` how it went.
pub fn redo(window: &mut Window, cx: &mut App) {
    step(Direction::Redo, window, cx);
}

fn step(direction: Direction, window: &mut Window, cx: &mut App) {
    let ops = cx.global_mut::<FileOps>();
    if ops.running > 0 || ops.stepping.is_some() {
        tell(&Notice::plain(text::BUSY), window, cx);
        return;
    }
    let Some(engine) = ops.engine.clone() else {
        tell(&unavailable(text::ENGINE_GONE.to_owned()), window, cx);
        return;
    };
    let taken = match direction {
        Direction::Undo => ops.history.take_undo(),
        Direction::Redo => ops.history.take_redo(),
    };
    let Some(record) = taken else {
        let nothing = match direction {
            Direction::Undo => text::NOTHING_TO_UNDO,
            Direction::Redo => text::NOTHING_TO_REDO,
        };
        tell(&Notice::plain(nothing), window, cx);
        return;
    };
    let tracker = Arc::new(Tracker::new());
    ops.stepping = Some(Arc::clone(&tracker));
    let plan = match direction {
        Direction::Undo => record.undo_plan(),
        Direction::Redo => record.redo.clone(),
    };
    let owner = crate::shell::native_window(window);
    let window_handle = window.window_handle();
    cx.spawn(async move |cx| {
        let report = run(&engine, plan.clone(), owner, tracker).await;
        let notice = cx.update(|cx| {
            let ops = cx.global_mut::<FileOps>();
            ops.stepping = None;
            // One that changed nothing isn't handed back: it drops off the history. One that
            // never reached the worker goes back where it was. A partial undo can be redone, and
            // what it couldn't reverse stays to undo.
            match (direction, &report) {
                (Direction::Undo, Some(r)) if r.done() > 0 => {
                    ops.history.undone(record.after_undo(&r.record));
                    if let Some(left) = record.not_undone(&r.outcomes) {
                        ops.history.keep_undo(left);
                    }
                }
                (Direction::Redo, Some(r)) if r.done() > 0 => {
                    ops.history.redone(r.record.clone());
                }
                (Direction::Undo, None) => ops.history.keep_undo(record.clone()),
                (Direction::Redo, None) => ops.history.undone(record.clone()),
                (_, Some(_)) => {}
            }
            if let Some(report) = &report {
                crate::tags::follow(&report.record.changes, cx);
                crate::tray::follow(&report.record.changes, cx);
            }
            announce(&plan, cx);
            match &report {
                Some(report) => notices::after_step(direction, &record, &plan, report),
                None => unavailable(text::ENGINE_GONE.to_owned()),
            }
        });
        let shown = cx.update_window(window_handle, |_, window, cx| tell(&notice, window, cx));
        if shown.is_err() && notice.level == Level::Warning {
            cx.update(|cx| tell_anywhere(&notice, cx));
        }
    })
    .detach();
}

/// The notice for a change that couldn't start, saying why.
pub(crate) fn unavailable(why: String) -> Notice {
    Notice {
        level: Level::Warning,
        title: Some(text::NOTHING_CHANGED_TITLE.to_owned()),
        text: why,
    }
}

/// A change ended with no window open: if something wasn't done, the windows come back to say so
/// (its card, if it has one, shows in them). Not if the user stopped it themselves.
fn tell_of_trouble(performed: &Performed, cx: &mut App) {
    if let Some(notice) = performed.notice() {
        if notice.level == Level::Warning {
            tell_anywhere(&notice, cx);
        }
        return;
    }
    let Performed::Ran {
        plan,
        report,
        checked,
        on_panel: true,
    } = performed
    else {
        return;
    };
    let trouble = notices::has_problem(plan, report)
        || checked.as_ref().is_some_and(|checked| !checked.all_match());
    if trouble && crate::operations::board(cx).read(cx).tells_of_trouble() {
        windows::come_back(cx);
    }
}

/// Shows `notice` in the window used last, opening the windows again if none is open: for
/// something the user must hear though the window that asked for it has closed.
pub fn tell_anywhere(notice: &Notice, cx: &mut App) {
    let Some(front) = windows::come_back(cx) else {
        log::debug!("no window to say what went wrong in");
        return;
    };
    // Once the window is there to show it.
    let notice = notice.clone();
    cx.defer(move |cx| {
        let told = front
            .handle
            .update(cx, |_, window, cx| tell(&notice, window, cx));
        if told.is_err() {
            log::debug!("the window closed before it could say what went wrong");
        }
    });
}

/// Shows `notice` in `window`.
pub fn tell(notice: &Notice, window: &mut Window, cx: &mut App) {
    let shown = match notice.level {
        Level::Info => Notification::info(notice.text.clone()),
        Level::Warning => Notification::warning(notice.text.clone()),
    };
    let shown = match &notice.title {
        Some(title) => shown.title(title.clone()),
        None => shown,
    };
    window.push_notification(shown, cx);
}
