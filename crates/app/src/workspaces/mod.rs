//! Workspaces (Phase 2 task 14): named sets of tabs. The rules (switching, names, deleting,
//! windows, start-up) live in [`shile_core::session::workspaces`]; workspaces are kept in the
//! session file.
//!
//! Since Phase 2 task 15 every window shows one workspace (the shell knows which, by its
//! [`WorkspaceId`]), and a workspace is shown in at most one window. This module changes the
//! workspaces on the user's behalf; the shell shows the change in its window, and
//! [`crate::windows`] finds the window showing a workspace (to bring it forward, or to tell it
//! its workspace was deleted). The tabs of every workspace in a window are always kept up to
//! date in the session by its shell, so switching never loses anything.
//!
//! - [`menu`]: the workspace picker at the bottom of the sidebar and its menu (switch, new workspace,
//!   new window, rename, delete).
//! - [`naming`]: typing a workspace's name in place (sidebar or settings page).
//!
//! Deleting asks for a second click instead of a dialog: the first click turns the item into
//! "Click again to delete" ([`delete_or_confirm`]).

pub mod menu;
pub mod naming;

use gpui::{App, Context, Global, Subscription};
use shile_core::section_order::Step;
use shile_core::session::{
    NewTabShows, Session, StartIn, StartPlan, StartTab, WorkspaceId, WorkspaceInfo, plan_start,
};
use shile_core::split::SplitLayout;

use crate::{kept_file, settings};

/// The workspace whose Delete was clicked once (by name), waiting for the second click.
#[derive(Clone, Default)]
struct Confirming(Option<String>);

impl Global for Confirming {}

/// Sets up the app-wide state (before the first window opens).
pub fn init(cx: &mut App) {
    cx.set_global(Confirming::default());
    naming::init(cx);
}

fn session(cx: &App) -> &Session {
    kept_file::current::<Session>(cx)
}

/// Every workspace, in menu order, as the window showing `here` sees them.
pub fn list(here: WorkspaceId, cx: &App) -> Vec<WorkspaceInfo> {
    session(cx).workspace_list(here)
}

/// The name of the workspace numbered `id`.
pub fn name_of(id: WorkspaceId, cx: &App) -> String {
    session(cx).workspace_name(id).to_owned()
}

/// Where the workspace numbered `id` sits in the menu.
pub fn position_of(id: WorkspaceId, cx: &App) -> Option<usize> {
    session(cx).position_of(id)
}

/// The number of the workspace at `position` in the menu.
pub fn id_at(position: usize, cx: &App) -> Option<WorkspaceId> {
    session(cx).workspaces.get(position).map(|w| w.id)
}

/// The workspace after `here` that no window shows, going round.
pub fn next(here: WorkspaceId, cx: &App) -> Option<WorkspaceId> {
    session(cx).next_workspace(here)
}

/// How the workspace numbered `id` is split.
pub fn split_of(id: WorkspaceId, cx: &App) -> SplitLayout {
    session(cx)
        .workspace(id)
        .map(|w| w.split)
        .unwrap_or_default()
}

/// Applies `edit` to the session (saved a moment later) and returns what it said.
fn change<R: Default>(cx: &mut App, edit: impl FnOnce(&mut Session) -> R) -> R {
    let mut answer = None;
    kept_file::change::<Session>(cx, |session| answer = Some(edit(session)));
    answer.unwrap_or_default()
}

/// The window showing `from` shows `to` instead (`from` is put away as it is). `false` if that
/// can't be (another window shows `to`, or it's gone).
pub fn switch(from: WorkspaceId, to: WorkspaceId, cx: &mut App) -> bool {
    let switched = change(cx, |session| session.switch_workspace(from, to));
    if switched {
        stop_confirming(cx);
    }
    switched
}

/// A new workspace with no tabs, not yet in a window. Returns its number.
pub fn add(cx: &mut App) -> WorkspaceId {
    change(cx, Session::add_workspace)
}

/// A new window shows the workspace numbered `id`.
pub fn open(id: WorkspaceId, cx: &mut App) -> bool {
    change(cx, |session| session.open_workspace(id))
}

/// Renames the workspace at `position`, if it's still the one called `old_name` (the list may
/// have changed while the name was being typed).
pub fn rename(position: usize, old_name: &str, name: &str, cx: &mut App) {
    change(cx, |session| {
        let same = session
            .workspaces
            .get(position)
            .is_some_and(|workspace| workspace.name == old_name);
        same && session.rename_workspace(position, name)
    });
}

/// Moves the workspace at `position` one place up or down the list.
pub fn move_one(position: usize, step: Step, cx: &mut App) {
    change(cx, |session| session.move_workspace(position, step));
}

/// Whether the Delete of the workspace called `name` was clicked once already.
pub fn is_confirming(name: &str, cx: &App) -> bool {
    cx.global::<Confirming>().0.as_deref() == Some(name)
}

/// Forgets a first click on Delete (the menu opened again, something else was chosen).
pub fn stop_confirming(cx: &mut App) {
    if cx.global::<Confirming>().0.is_some() {
        cx.set_global(Confirming(None));
    }
}

/// Delete was clicked on the workspace at `position`: the first click asks for another, the
/// second deletes it (closing its tabs; no file is touched). A window showing it shows another
/// workspace instead, or closes. Returns whether it was deleted.
pub fn delete_or_confirm(position: usize, cx: &mut App) -> bool {
    let Some(workspace) = session(cx).workspaces.get(position).map(|w| w.name.clone()) else {
        return false;
    };
    if !is_confirming(&workspace, cx) {
        cx.set_global(Confirming(Some(workspace)));
        return false;
    }
    stop_confirming(cx);
    if let Some(deleted) = change(cx, |session| session.delete_workspace(position))
        && deleted.was_open
    {
        crate::windows::workspace_deleted(deleted, cx);
    }
    true
}

/// What side `index` of the workspace numbered `id` opens with: its tabs as they were left, or
/// (for a new workspace, or a side it never had) a new tab as the "New tabs show" setting says.
pub fn side_plan(id: WorkspaceId, index: usize, cx: &App) -> StartPlan {
    let user_folder = crate::pane::user_folder();
    let saved = session(cx)
        .workspace(id)
        .and_then(|w| w.sides.get(index))
        .filter(|side| !side.tabs.is_empty());
    if let Some(side) = saved {
        return plan_start(Some(side), StartIn::LastTabs, None, &user_folder);
    }
    let start = match settings::current(cx).new_tab {
        NewTabShows::HomePage => StartTab::Home,
        NewTabShows::UserFolder => StartTab::Folder(user_folder),
    };
    StartPlan {
        tabs: vec![(start, false)],
        active: 0,
    }
}

/// Calls `on_change` on `view` when the list of workspaces (names, order, tab counts, which are in
/// windows), a pending Delete or a name being typed changes: what the menu and settings page show.
pub fn observe<V: 'static>(
    cx: &mut Context<V>,
    on_change: impl Fn(&mut V, &mut Context<V>) + Clone + 'static,
) -> [Subscription; 3] {
    // Seen from no window: which are in a window still shows as `elsewhere`.
    let mut shown = list(0, cx);
    let on_list = on_change.clone();
    let on_confirm = on_change.clone();
    [
        kept_file::observe::<Session, V>(cx, move |view, cx| {
            // The session also changes with every folder opened: only the list matters here.
            let now = list(0, cx);
            if now != shown {
                shown = now;
                on_list(view, cx);
            }
        }),
        cx.observe_global::<Confirming>(move |view, cx| on_confirm(view, cx)),
        naming::observe(cx, on_change),
    ]
}
