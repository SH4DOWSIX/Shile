//! Workspaces (Phase 2 task 14): named sets of tabs, kept in the session. Since task 15 each window
//! shows one workspace, and a workspace is shown in at most one window.
//!
//! Workspaces are **live** (owner's choice, 2026-12-03): a window's workspace keeps its tabs as
//! they're used. Switching a window to another workspace puts the one it showed away exactly as it
//! is (each side's tabs, which are pinned, which is chosen, and the split) and brings the other
//! back as it was left. Nothing is lost by switching.
//!
//! **Windows** (owner's choice, 2026-12-03): every window is a workspace. A new window starts a new
//! workspace ("Workspace N"). A workspace already shown in another window can't be switched to (the
//! app brings that window forward instead). When a window closes while others stay open, its
//! workspace is kept if the user gave it a name, and forgotten if not, so throwaway windows don't
//! fill the menu ([`Session::window_closed`]). The last window to close is quitting: every window
//! still open then comes back at the next start.
//!
//! **Start-up.** With one workspace, the "Start in" setting decides what the window opens with, as
//! before. With more than one, every window comes back as it was left, whatever that setting says
//! ([`Session::start_in`]): a workspace keeps its tabs.
//!
//! Names are trimmed, never blank and never repeated (letter case ignored): a name already taken
//! gets a number ("Work 2"). Each workspace also has a number of its own ([`WorkspaceId`]) that
//! stays the same through renaming and moving, by which windows know theirs.

use serde::{Deserialize, Serialize};

use super::placement::WindowPlacement;
use super::{SavedSide, Session, StartIn};
use crate::lenient::{lenient, lenient_list};
use crate::section_order::Step;
use crate::split::SplitLayout;

/// The name of the first workspace (and of one whose stored name is blank).
pub const FIRST_NAME: &str = "Main";

/// What new workspaces are called, followed by a number ("Workspace 2").
const NEW_NAME: &str = "Workspace";

/// The longest name kept, in characters (longer ones are cut).
pub const MAX_NAME: usize = 60;

/// A workspace's own number: never 0, never shared, unchanged by renaming or moving.
pub type WorkspaceId = u64;

/// One workspace: its name and tabs, and its window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    #[serde(deserialize_with = "lenient")]
    pub id: WorkspaceId,
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    /// Whether the user gave it its name (or it's "Main", or it's from before windows had a
    /// workspace each): such a workspace is kept when its window closes.
    #[serde(deserialize_with = "lenient")]
    pub named: bool,
    /// Each side's tabs, left (or top) first. A second side is kept while the split is off.
    #[serde(deserialize_with = "lenient_list")]
    pub sides: Vec<SavedSide>,
    #[serde(deserialize_with = "lenient")]
    pub split: SplitLayout,
    /// Where its window was last (also where it opens next time).
    #[serde(deserialize_with = "lenient")]
    pub window: Option<WindowPlacement>,
    /// Whether a window shows it (when Shile closed: that window comes back at start-up).
    #[serde(deserialize_with = "lenient")]
    pub open: bool,
}

impl Default for Workspace {
    /// A workspace as read when a value is missing: a kept one, not shown in a window.
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            named: true,
            sides: Vec::new(),
            split: SplitLayout::default(),
            window: None,
            open: false,
        }
    }
}

impl Workspace {
    /// "Main", in a window: what a fresh session holds.
    pub fn first() -> Self {
        Self {
            id: 1,
            name: FIRST_NAME.to_owned(),
            open: true,
            ..Self::default()
        }
    }

    /// How many tabs it shows (both sides when split; a second side kept while the split is off
    /// doesn't count).
    pub fn tab_count(&self) -> usize {
        self.sides
            .iter()
            .take(self.split.sides())
            .map(|side| side.tabs.len())
            .sum()
    }
}

/// One workspace as the menu and the settings page list it, seen from one window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub id: WorkspaceId,
    pub name: String,
    /// Whether it's the one this window shows.
    pub here: bool,
    /// Whether another window shows it.
    pub elsewhere: bool,
    /// How many tabs it shows.
    pub tabs: usize,
}

/// What deleting a workspace did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deleted {
    /// The workspace deleted.
    pub id: WorkspaceId,
    /// Whether a window showed it: that window must show `replacement`, or close if there's none.
    pub was_open: bool,
    /// The workspace now shown in its window instead (one no window showed), if it was open.
    pub replacement: Option<WorkspaceId>,
}

impl Session {
    /// Makes a session just read safe to use: at least one workspace, each with a number of its
    /// own and a name, at least one in a window, and `front` one of those.
    pub(super) fn tidy(&mut self) {
        if self.workspaces.is_empty() {
            self.workspaces.push(Workspace::first());
        }
        let mut next = self.workspaces.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        let mut seen = std::collections::HashSet::new();
        for workspace in &mut self.workspaces {
            if workspace.id == 0 || !seen.insert(workspace.id) {
                workspace.id = next;
                seen.insert(next);
                next += 1;
            }
            workspace.name = shown_name(&workspace.name);
        }
        if !self.workspaces.iter().any(|w| w.open) {
            let front = self.position_of(self.front).unwrap_or(0);
            self.workspaces[front].open = true;
        }
        if !self.workspace(self.front).is_some_and(|w| w.open) {
            self.front = self.open_workspaces().last().copied().unwrap_or(0);
        }
    }

    /// The workspace numbered `id`, if there is one.
    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    fn workspace_mut(&mut self, id: WorkspaceId) -> Option<&mut Workspace> {
        self.workspaces.iter_mut().find(|w| w.id == id)
    }

    /// Where the workspace numbered `id` sits in menu order.
    pub fn position_of(&self, id: WorkspaceId) -> Option<usize> {
        self.workspaces.iter().position(|w| w.id == id)
    }

    /// How many workspaces there are (always at least one).
    pub fn workspace_count(&self) -> usize {
        self.workspaces.len()
    }

    /// The name of the workspace numbered `id` (empty if there's none).
    pub fn workspace_name(&self, id: WorkspaceId) -> &str {
        self.workspace(id).map_or("", |w| w.name.as_str())
    }

    /// Every workspace, in menu order, as seen from the window showing `here`.
    pub fn workspace_list(&self, here: WorkspaceId) -> Vec<WorkspaceInfo> {
        self.workspaces
            .iter()
            .map(|w| WorkspaceInfo {
                id: w.id,
                name: w.name.clone(),
                here: w.id == here,
                elsewhere: w.open && w.id != here,
                tabs: w.tab_count(),
            })
            .collect()
    }

    /// The workspaces shown in windows, in menu order but with the one last in front at the end
    /// (start-up opens them in this order, so it ends up on top).
    pub fn open_workspaces(&self) -> Vec<WorkspaceId> {
        let mut open: Vec<WorkspaceId> = self
            .workspaces
            .iter()
            .filter(|w| w.open)
            .map(|w| w.id)
            .collect();
        if let Some(at) = open.iter().position(|&id| id == self.front) {
            let front = open.remove(at);
            open.push(front);
        }
        open
    }

    /// The workspace after `here` that no window shows, going round (`None` if there's none).
    pub fn next_workspace(&self, here: WorkspaceId) -> Option<WorkspaceId> {
        let count = self.workspaces.len();
        let start = self.position_of(here)?;
        (1..count)
            .map(|step| &self.workspaces[(start + step) % count])
            .find(|w| !w.open)
            .map(|w| w.id)
    }

    /// The window showing `from` shows `to` instead: `from` is put away as it is, `to` comes in
    /// where that window is. `false` (nothing changes) if either is missing, they're the same, or
    /// another window shows `to`.
    pub fn switch_workspace(&mut self, from: WorkspaceId, to: WorkspaceId) -> bool {
        let usable = from != to
            && self.workspace(from).is_some()
            && self.workspace(to).is_some_and(|w| !w.open);
        if !usable {
            return false;
        }
        let window = self.workspace(from).and_then(|w| w.window);
        if let Some(old) = self.workspace_mut(from) {
            old.open = false;
        }
        if let Some(new) = self.workspace_mut(to) {
            new.open = true;
            new.window = window.or(new.window);
        }
        if self.front == from {
            self.front = to;
        }
        true
    }

    /// A new workspace with no tabs yet, after the others, not yet in a window (see
    /// [`Self::switch_workspace`] and [`Self::open_workspace`]). Its name is the first free
    /// "Workspace N", which doesn't count as a name the user gave. Returns its number.
    pub fn add_workspace(&mut self) -> WorkspaceId {
        let name = (2..)
            .map(|n| format!("{NEW_NAME} {n}"))
            .find(|name| !taken(&self.workspaces, name, None))
            .unwrap_or_else(|| NEW_NAME.to_owned());
        let id = self.workspaces.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        self.workspaces.push(Workspace {
            id,
            name,
            named: false,
            ..Workspace::default()
        });
        id
    }

    /// A new window shows the workspace numbered `id`. `false` if there's none, or a window
    /// already shows it.
    pub fn open_workspace(&mut self, id: WorkspaceId) -> bool {
        match self.workspace_mut(id) {
            Some(workspace) if !workspace.open => {
                workspace.open = true;
                true
            }
            _ => false,
        }
    }

    /// Renames the workspace at `position`; it then counts as named (kept when its window
    /// closes). A blank name changes nothing; a name another one has gets a number. `false` if the
    /// name didn't change.
    pub fn rename_workspace(&mut self, position: usize, name: &str) -> bool {
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        let name = name.trim();
        if name.is_empty() || position >= self.workspaces.len() {
            return false;
        }
        let name = unique(&self.workspaces, name, position);
        let workspace = &mut self.workspaces[position];
        workspace.named = true;
        let changed = workspace.name != name;
        workspace.name = name;
        changed
    }

    /// Deletes the workspace at `position` (its tabs close; no file is touched). The last one
    /// can't be deleted. If a window showed it, the next workspace no window shows (or the one
    /// before) comes into that window; if every other one is in a window, that window must close.
    pub fn delete_workspace(&mut self, position: usize) -> Option<Deleted> {
        if self.workspaces.len() < 2 || position >= self.workspaces.len() {
            return None;
        }
        let gone = self.workspaces.remove(position);
        let mut deleted = Deleted {
            id: gone.id,
            was_open: gone.open,
            replacement: None,
        };
        if gone.open {
            let count = self.workspaces.len();
            let next = (0..count)
                .map(|step| (position + step) % count)
                .find(|&at| !self.workspaces[at].open);
            if let Some(at) = next {
                let replacement = &mut self.workspaces[at];
                replacement.open = true;
                replacement.window = gone.window.or(replacement.window);
                deleted.replacement = Some(replacement.id);
            }
            if self.front == gone.id {
                self.front = deleted
                    .replacement
                    .or_else(|| self.open_workspaces().last().copied())
                    .unwrap_or(0);
            }
        }
        Some(deleted)
    }

    /// Moves the workspace at `position` one place up or down the list. `false` if it can't go
    /// further.
    pub fn move_workspace(&mut self, position: usize, step: Step) -> bool {
        let count = self.workspaces.len();
        let target = match step {
            Step::Up => position.checked_sub(1),
            Step::Down => Some(position + 1),
        };
        let Some(target) = target.filter(|&target| target < count && position < count) else {
            return false;
        };
        self.workspaces.swap(position, target);
        true
    }

    /// The window showing `id` closed. When it was `last` (Shile is quitting), it stays marked as
    /// shown, to come back next time. Otherwise the workspace is put away if it's named, or
    /// forgotten if not (never the last workspace).
    pub fn window_closed(&mut self, id: WorkspaceId, last: bool) {
        if last {
            return;
        }
        let Some(position) = self.position_of(id) else {
            return;
        };
        if self.workspaces[position].named || self.workspaces.len() < 2 {
            self.workspaces[position].open = false;
        } else {
            self.workspaces.remove(position);
        }
        if self.front == id {
            self.front = self.open_workspaces().last().copied().unwrap_or(0);
        }
    }

    /// The window showing `id` came to the front. `false` if it already was.
    pub fn set_front(&mut self, id: WorkspaceId) -> bool {
        let changed = self.front != id && self.workspace(id).is_some();
        if changed {
            self.front = id;
        }
        changed
    }

    /// Records side `index`'s tabs in the workspace numbered `id`.
    pub fn set_side(&mut self, id: WorkspaceId, index: usize, side: SavedSide) {
        if let Some(workspace) = self.workspace_mut(id) {
            if workspace.sides.len() <= index {
                workspace.sides.resize_with(index + 1, SavedSide::default);
            }
            workspace.sides[index] = side;
        }
    }

    /// Forgets the tabs of side `index` and any after it in the workspace numbered `id` (that side
    /// was closed by closing its last tab, so splitting again starts afresh).
    pub fn forget_sides_from(&mut self, id: WorkspaceId, index: usize) {
        if let Some(workspace) = self.workspace_mut(id) {
            workspace.sides.truncate(index);
        }
    }

    /// Records whether and how the window showing `id` is split.
    pub fn set_split(&mut self, id: WorkspaceId, split: SplitLayout) {
        if let Some(workspace) = self.workspace_mut(id) {
            workspace.split = split;
        }
    }

    /// Records where the window showing `id` is.
    pub fn set_window(&mut self, id: WorkspaceId, placement: WindowPlacement) {
        if let Some(workspace) = self.workspace_mut(id) {
            workspace.window = Some(placement);
        }
    }

    /// What windows should open with at start-up: the "Start in" `setting` while there's one
    /// workspace; the tabs from last time once there are more (a workspace keeps its tabs).
    pub fn start_in(&self, setting: StartIn) -> StartIn {
        if self.workspaces.len() < 2 {
            setting
        } else {
            StartIn::LastTabs
        }
    }
}

/// A stored name as shown: a blank one (from a hand-edited file) reads as "Main".
fn shown_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        FIRST_NAME.to_owned()
    } else {
        name.to_owned()
    }
}

/// Whether a workspace other than the one at `except` is already called `name` (letter case
/// ignored).
fn taken(all: &[Workspace], name: &str, except: Option<usize>) -> bool {
    let wanted = name.to_lowercase();
    all.iter()
        .enumerate()
        .any(|(index, w)| Some(index) != except && w.name.to_lowercase() == wanted)
}

/// `name`, or the first "name N" no other workspace has.
fn unique(all: &[Workspace], name: &str, position: usize) -> String {
    if !taken(all, name, Some(position)) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|candidate| !taken(all, candidate, Some(position)))
        .unwrap_or_else(|| name.to_owned())
}
