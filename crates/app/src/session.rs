//! The app's session (Phase 2 task 4): read at start-up on a helper thread, kept up to date while
//! Shile runs, and saved in the background a moment after each change and once more at quit (the
//! UI thread never does I/O).
//!
//! What it holds and the start-up rules live in [`shile_core::session`]; the safe file handling
//! in `shile_core::json_store`. Since Phase 2 task 15 every window shows one workspace, named by
//! its [`WorkspaceId`]: each window's shell reports where the window is and what its sides show
//! through [`remember_window`], [`remember_side`] and [`remember_split`]; `main` asks
//! [`open_at_start`] which windows to open and [`window_bounds`] where; the shell asks
//! [`start_split`] and [`start_plan`] what to open with. Turning the split on later asks
//! [`second_side_plan`].
//!
//! A session file that can't be used only means the tabs aren't restored: it's logged (and a
//! damaged one kept as a backup) without bothering the user. The loading and saving are the
//! shared [`crate::kept_file`]'s.

use gpui::{App, Bounds, Global, WindowBounds, point, px, size};
use shile_core::Location;
use shile_core::session::{
    Area, Session, StartIn, StartPlan, StartTab, WindowPlacement, WorkspaceId, plan_start,
};
use shile_core::split::SplitLayout;

use crate::kept_file::{self, Loaded};
use crate::settings;

/// The window size used when none is remembered (or the remembered one is unusable).
const DEFAULT_SIZE: (f32, f32) = (1280., 760.);

/// Starts reading `session.json` on a helper thread, overlapping GPUI's own start-up. Collect the
/// result with [`finish_loading`].
pub fn start_loading() -> std::io::Result<std::thread::JoinHandle<Loaded<Session>>> {
    kept_file::start_loading(shile_core::session::default_store)
}

/// Waits for [`start_loading`] (only ever before the first window exists). Never fails: any
/// problem means nothing is remembered.
pub fn finish_loading(
    loading: std::io::Result<std::thread::JoinHandle<Loaded<Session>>>,
) -> Loaded<Session> {
    kept_file::finish_loading(loading, shile_core::session::default_store)
}

/// What was remembered at start-up (read by `main` and the shell before the first window opens).
struct AtStart(Session);

impl Global for AtStart {}

/// Makes the loaded session the app's, and arranges a final save at quit.
pub fn init(loaded: Loaded<Session>, cx: &mut App) {
    cx.set_global(AtStart(loaded.value().clone()));
    kept_file::init(loaded, cx);
}

/// The windows open again as at a start: what's remembered now is what was remembered then.
pub fn start_again(cx: &mut App) {
    let now = kept_file::current::<Session>(cx).clone();
    cx.set_global(AtStart(now));
}

fn at_start(cx: &App) -> &Session {
    &cx.global::<AtStart>().0
}

/// The workspaces whose windows open at start-up, the one last in front at the end.
pub fn open_at_start(cx: &App) -> Vec<WorkspaceId> {
    at_start(cx).open_workspaces()
}

/// The screens, as areas on the desktop.
fn screens(cx: &App) -> Vec<Area> {
    cx.displays()
        .iter()
        .map(|display| {
            let bounds = display.bounds();
            Area {
                x: bounds.origin.x.into(),
                y: bounds.origin.y.into(),
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
            }
        })
        .collect()
}

/// Where the window showing `id` opens: where it was last time if that's still on a screen,
/// otherwise centred at the remembered size (or the default one).
pub fn window_bounds(id: WorkspaceId, cx: &App) -> WindowBounds {
    let remembered = kept_file::current::<Session>(cx)
        .workspace(id)
        .and_then(|workspace| workspace.window);
    bounds_for(remembered, cx)
}

/// Where a window remembered at `remembered` opens.
pub fn bounds_for(remembered: Option<WindowPlacement>, cx: &App) -> WindowBounds {
    let screens = screens(cx);
    let (width, height) = remembered
        .filter(|placement| placement.area.is_sane())
        .map_or(DEFAULT_SIZE, |placement| {
            (placement.area.width, placement.area.height)
        });
    let Some(placement) = remembered.filter(|placement| placement.fits_on(&screens)) else {
        return WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx));
    };
    let area = placement.area;
    let bounds = Bounds::new(point(px(area.x), px(area.y)), size(px(width), px(height)));
    if placement.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// Whether the window showing `id` opens split at start-up, as it was last time.
pub fn start_split(id: WorkspaceId, cx: &App) -> SplitLayout {
    at_start(cx)
        .workspace(id)
        .map(|workspace| workspace.split)
        .unwrap_or_default()
}

/// What side `index` (0 = left or top) of the window showing `id` opens with at start-up,
/// following the "Start in" setting.
pub fn start_plan(id: WorkspaceId, index: usize, cx: &App) -> StartPlan {
    let settings = settings::current(cx);
    let chosen = settings
        .start_folder
        .as_deref()
        .and_then(|path| Location::parse_with(path, None, &|_| None).ok());
    let remembered = at_start(cx);
    let saved = remembered
        .workspace(id)
        .and_then(|workspace| workspace.sides.get(index));
    // With more than one workspace, every window comes back as it was left.
    plan_start(
        saved,
        remembered.start_in(settings.start_in),
        chosen.as_ref(),
        &crate::pane::user_folder(),
    )
}

/// What the second side of the window showing `id` opens with when it's split: the tabs it had
/// the last time it was open, or else `start` (what the first side shows: a folder or the Home
/// page).
pub fn second_side_plan(id: WorkspaceId, start: StartTab, cx: &App) -> StartPlan {
    let saved = kept_file::current::<Session>(cx)
        .workspace(id)
        .and_then(|workspace| workspace.sides.get(1))
        .filter(|side| !side.tabs.is_empty());
    match saved {
        Some(side) => plan_start(
            Some(side),
            StartIn::LastTabs,
            None,
            &crate::pane::user_folder(),
        ),
        None => StartPlan {
            tabs: vec![(start, false)],
            active: 0,
        },
    }
}

/// Records whether and how the window showing `id` is split (called whenever that changes).
pub fn remember_split(id: WorkspaceId, split: SplitLayout, cx: &mut App) {
    change(cx, |session| session.set_split(id, split));
}

/// Forgets the tabs of side `index` and any after it in the window showing `id` (that side was
/// closed by closing its last tab, so splitting again starts afresh).
pub fn forget_sides_from(id: WorkspaceId, index: usize, cx: &mut App) {
    change(cx, |session| session.forget_sides_from(id, index));
}

/// Records where the window showing `id` is (called whenever it moves or changes size). An
/// unusable size is ignored.
pub fn remember_window(id: WorkspaceId, bounds: WindowBounds, cx: &mut App) {
    let area = bounds.get_bounds();
    let placement = WindowPlacement {
        area: Area {
            x: area.origin.x.into(),
            y: area.origin.y.into(),
            width: area.size.width.into(),
            height: area.size.height.into(),
        },
        // A full-screen window comes back maximised.
        maximized: !matches!(bounds, WindowBounds::Windowed(_)),
    };
    // While the window closes, Windows reports it as empty: keep the last real placement.
    if !placement.area.is_sane() {
        return;
    }
    change(cx, |session| session.set_window(id, placement));
}

/// Records side `index`'s tabs in the window showing `id` (called whenever they change).
pub fn remember_side(
    id: WorkspaceId,
    index: usize,
    side: shile_core::session::SavedSide,
    cx: &mut App,
) {
    change(cx, |session| session.set_side(id, index, side));
}

/// Records that the window showing `id` came to the front.
pub fn remember_front(id: WorkspaceId, cx: &mut App) {
    if kept_file::current::<Session>(cx).front != id {
        change(cx, |session| {
            session.set_front(id);
        });
    }
}

/// Applies `edit` and, if anything changed, saves a moment later.
fn change(cx: &mut App, edit: impl FnOnce(&mut Session)) {
    kept_file::change(cx, edit);
}
