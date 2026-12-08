//! Shile's windows (Phase 2 task 15): opening them, knowing which workspace each shows, and what
//! happens when one closes.
//!
//! Every window shows one workspace (owner's choice, 2026-12-03; the rules are in
//! [`shile_core::session::workspaces`]). Start-up opens a window for each workspace that was in a
//! window when Shile closed ([`open_at_start`]). **Ctrl+N** opens a new window with a new
//! workspace, a little below and to the right of the one it came from ([`new_window`]). Choosing a
//! workspace that another window shows brings that window forward ([`bring_forward`]). A tab
//! dragged out of a window opens in a new one ([`open_with_tab`]) or joins the window it was let go
//! over ([`at_native`] finds it; [`crate::tab_moving`] decides).
//!
//! Folders asked for from outside Shile ([`crate::launch`]) open in the window used last
//! ([`front`]) or a new one ([`open_showing`]).
//!
//! When a window closes while others stay open, its workspace is put away if it has a name the
//! user gave, or forgotten if not. Closing the last window quits Shile (GPUI's rule on Windows),
//! and every window open then comes back next time. With "Keep running in the background" on, Shile
//! stays instead ([`crate::background`]), and [`come_back`] opens the windows as a start would.
//!
//! A window is told through its shell when its workspace is deleted elsewhere (the settings page
//! of another window): it shows the replacement, or closes if every other workspace is in a
//! window ([`workspace_deleted`]). Such work is deferred to after the current update, since the
//! window asking may be the one changed.

use gpui::{
    AnyWindowHandle, App, AppContext as _, Global, SharedString, TitlebarOptions, WeakEntity,
    Window, WindowBounds, WindowOptions, point, px, size,
};
use gpui_component::{Root, WindowExt as _, notification::Notification};
use shile_core::session::{Deleted, Session, WorkspaceId};
use shile_core::{Location, Place};
use shile_platform::window_frame;

use crate::pane::tab_moves::MovedTab;
use crate::shell::{Opening, Shell};
use crate::{background, explorer, kept_file, session, settings, strings, workspaces};

/// How far a new window sits from the one it came from, across and down.
const CASCADE: f32 = 32.;

/// One open window.
struct OpenWindow {
    handle: AnyWindowHandle,
    shell: WeakEntity<Shell>,
    /// The workspace it shows (0 once that was deleted and the window is closing).
    workspace: WorkspaceId,
    /// The number Windows knows it by.
    native: Option<window_frame::WindowId>,
    /// Takes files dragged onto the window ([`crate::drag_drop`]) while kept.
    _drops: Option<shile_platform::drop_target::Registration>,
}

impl OpenWindow {
    fn found(&self) -> ShileWindow {
        ShileWindow {
            handle: self.handle,
            shell: self.shell.clone(),
        }
    }
}

/// One of Shile's windows, found by [`at_native`] or [`front`].
pub struct ShileWindow {
    pub handle: AnyWindowHandle,
    pub shell: WeakEntity<Shell>,
}

/// Every open window.
#[derive(Default)]
struct Windows(Vec<OpenWindow>);

impl Global for Windows {}

/// Sets up the list of windows and follows windows closing (before the first window opens).
pub fn init(cx: &mut App) {
    cx.set_global(Windows::default());
    // Also when quitting with windows open, and before anything else that runs then: stopping a copy
    // can take a while, and a folder asked for meanwhile would be lost.
    cx.on_app_quit(|_| {
        shile_platform::single_instance::stop_listening();
        async {}
    })
    .detach();
    cx.on_window_closed(|cx, closed| {
        let mut gone = None;
        cx.global_mut::<Windows>().0.retain(|open| {
            let this = open.handle.window_id() == closed;
            if this {
                gone = Some(open.workspace);
            }
            !this
        });
        // GPUI forgets the window before telling, so with no windows left Shile quits, or stays
        // without one. Either way the last one comes back next time.
        let last = cx.windows().is_empty();
        if last && background::is_on(cx) {
            background::last_window_closed(cx);
        } else if last {
            shile_platform::single_instance::stop_listening();
        }
        if let Some(id) = gone.filter(|&id| id != 0) {
            kept_file::change::<Session>(cx, |session| session.window_closed(id, last));
        }
    })
    .detach();
}

/// Opens the windows that were open when Shile last closed (the one last in front opens last, so
/// it's on top). Quits if none could open.
pub fn open_at_start(cx: &mut App) {
    if !open_remembered(cx) {
        cx.quit();
    }
}

/// The window used last, brought to the front. With none open (Shile runs in the background), the
/// windows open first, as they would if Shile were started. `None` if there's no window to be had.
pub fn come_back(cx: &mut App) -> Option<ShileWindow> {
    if cx.windows().is_empty() {
        if !background::is_on(cx) {
            // Shile is quitting.
            return None;
        }
        session::start_again(cx);
        open_remembered(cx);
    }
    let front = front(cx)?;
    activate(&front, cx);
    Some(front)
}

/// Opens the windows the session remembers. `false` if none could open.
fn open_remembered(cx: &mut App) -> bool {
    let mut opened = false;
    for id in session::open_at_start(cx) {
        let bounds = session::window_bounds(id, cx);
        opened |= open(id, bounds, Opening::Start, cx);
    }
    opened
}

/// Ctrl+N: a new window with a new workspace, a little below and to the right of `from`, the
/// same size (never maximised).
pub fn new_window(from: &Window, cx: &mut App) {
    let bounds = beside(from);
    // Opened after the update that asked for it (a window can't open inside another's update).
    cx.defer(move |cx| {
        let id = workspaces::add(cx);
        workspaces::open(id, cx);
        if !open(id, bounds, Opening::Later, cx) {
            kept_file::change::<Session>(cx, |session| session.window_closed(id, false));
        }
    });
}

/// Where a new window opens: a little below and to the right of `from`, the same size.
fn beside(from: &Window) -> WindowBounds {
    let area = from.window_bounds().get_bounds();
    WindowBounds::Windowed(gpui::Bounds::new(
        point(area.origin.x + px(CASCADE), area.origin.y + px(CASCADE)),
        area.size,
    ))
}

/// The window used last.
pub fn front(cx: &App) -> Option<ShileWindow> {
    let front = kept_file::current::<Session>(cx).front;
    let open = &cx.global::<Windows>().0;
    open.iter()
        .find(|window| window.workspace == front)
        .or_else(|| open.last())
        .map(OpenWindow::found)
}

/// Brings `window` to the front, also when it's minimised.
pub fn activate(window: &ShileWindow, cx: &mut App) {
    let done = window
        .handle
        .update(cx, |_, window, _| window.activate_window());
    if done.is_err() {
        log::debug!("the window to bring forward closed");
    }
}

/// Shows a warning that stays until it's closed, in the window used last.
pub fn warn(title: &'static str, message: SharedString, cx: &mut App) {
    let Some(front) = front(cx) else {
        return;
    };
    let told = front.handle.update(cx, |_, window, cx| {
        window.push_notification(
            Notification::warning(message).title(title).autohide(false),
            cx,
        );
    });
    if told.is_err() {
        log::debug!("the window closed before its warning: {title}");
    }
}

/// Shile was started again and new windows are wanted: what Ctrl+N does in the window used last.
pub fn new_window_beside_front(cx: &mut App) {
    if let Some(front) = front(cx)
        && front
            .handle
            .update(cx, |_, window, cx| new_window(window, cx))
            .is_err()
    {
        log::debug!("the window used last closed before another could open");
    }
}

/// A new window showing `folder`, with a new workspace, beside the window used last and in front.
/// `None` if Windows refused.
pub fn open_showing(folder: Location, cx: &mut App) -> Option<ShileWindow> {
    let bounds = front(cx)
        .and_then(|front| front.handle.update(cx, |_, window, _| beside(window)).ok())
        .unwrap_or_else(|| session::bounds_for(None, cx));
    let id = workspaces::add(cx);
    workspaces::open(id, cx);
    let place = Place::from(folder.clone());
    if !open(id, bounds, Opening::Showing(folder), cx) {
        kept_file::change::<Session>(cx, |session| session.window_closed(id, false));
        return None;
    }
    let opened = cx.global::<Windows>().0.last().map(OpenWindow::found)?;
    explorer::visited(&place, cx);
    activate(&opened, cx);
    Some(opened)
}

/// A tab dragged out of its window: a new window at `bounds` holding just that tab, with a new
/// workspace. `false` if Windows refused (the tab then stays where it was).
pub fn open_with_tab(moved: MovedTab, bounds: WindowBounds, cx: &mut App) -> bool {
    let id = workspaces::add(cx);
    workspaces::open(id, cx);
    let opened = open(id, bounds, Opening::WithTab(moved), cx);
    if !opened {
        kept_file::change::<Session>(cx, |session| session.window_closed(id, false));
    }
    opened
}

/// Opens a window showing the workspace numbered `id`. `false` if Windows refused.
fn open(id: WorkspaceId, bounds: WindowBounds, opening: Opening, cx: &mut App) -> bool {
    background::window_opening(cx);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(strings::APP_NAME.into()),
            // Keep the native frame but hide its caption: `shell` draws the title bar.
            appears_transparent: true,
            ..Default::default()
        }),
        window_min_size: Some(size(px(640.), px(400.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        // After the window's root exists: notices need it. Only the first window tells.
        if matches!(opening, Opening::Start) && cx.global::<Windows>().0.is_empty() {
            window.defer(cx, settings::report_load_problem);
        }
        let shell = cx.new(|cx| Shell::new(id, opening, window, cx));
        let drops = crate::drag_drop::install(window, cx);
        cx.global_mut::<Windows>().0.push(OpenWindow {
            handle: window.window_handle(),
            shell: shell.downgrade(),
            workspace: id,
            native: crate::shell::native_window(window),
            _drops: drops,
        });
        cx.new(|cx| Root::new(shell, window, cx))
    });
    match opened {
        Ok(_) => true,
        Err(e) => {
            log::error!("could not open a window: {e:#}");
            if cx.windows().is_empty() && background::is_on(cx) {
                background::last_window_closed(cx);
            }
            false
        }
    }
}

/// The window showing `window` now shows the workspace numbered `id` (it switched).
pub fn showing(window: &Window, id: WorkspaceId, cx: &mut App) {
    let handle = window.window_handle();
    if let Some(open) = cx
        .global_mut::<Windows>()
        .0
        .iter_mut()
        .find(|open| open.handle == handle)
    {
        open.workspace = id;
    }
}

/// The workspace `window` shows (0 if it isn't one of Shile's).
pub fn workspace_of(window: &Window, cx: &App) -> WorkspaceId {
    let handle = window.window_handle();
    cx.global::<Windows>()
        .0
        .iter()
        .find(|open| open.handle == handle)
        .map_or(0, |open| open.workspace)
}

/// Brings forward the window showing the workspace numbered `id`. `false` if no window shows it.
pub fn bring_forward(id: WorkspaceId, cx: &mut App) -> bool {
    let Some(handle) = window_of(id, cx) else {
        return false;
    };
    cx.defer(move |cx| {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_err()
        {
            log::debug!("the window to bring forward closed");
        }
    });
    true
}

/// The Shile window Windows knows as `native`, if it's one of ours.
pub fn at_native(native: window_frame::WindowId, cx: &App) -> Option<ShileWindow> {
    cx.global::<Windows>()
        .0
        .iter()
        .find(|open| open.native == Some(native))
        .map(OpenWindow::found)
}

fn window_of(id: WorkspaceId, cx: &App) -> Option<AnyWindowHandle> {
    cx.global::<Windows>()
        .0
        .iter()
        .find(|open| open.workspace == id)
        .map(|open| open.handle)
}

/// A workspace shown in a window was deleted: that window shows the replacement, or closes.
pub fn workspace_deleted(deleted: Deleted, cx: &mut App) {
    let Some(open) = cx
        .global_mut::<Windows>()
        .0
        .iter_mut()
        .find(|open| open.workspace == deleted.id)
    else {
        return;
    };
    let (handle, shell) = (open.handle, open.shell.clone());
    // Already gone from the session: closing the window mustn't touch another with its number.
    open.workspace = deleted.replacement.unwrap_or(0);
    cx.defer(move |cx| {
        let done = handle.update(cx, |_, window, cx| match deleted.replacement {
            Some(replacement) => {
                if shell
                    .update(cx, |shell, cx| {
                        shell.show_workspace(replacement, window, cx)
                    })
                    .is_err()
                {
                    log::debug!("the window's shell went before its workspace was replaced");
                }
            }
            None => window.remove_window(),
        });
        if done.is_err() {
            log::debug!("the window of a deleted workspace had already closed");
        }
    });
}
