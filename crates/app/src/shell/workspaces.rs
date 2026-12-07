//! The window's part in workspaces (Phase 2 tasks 14 and 15, [`crate::workspaces`]): switching
//! this window to another workspace replaces its sides with that workspace's, split as it was
//! left; choosing one another window shows brings that window forward instead. Also what needs the
//! window: a new workspace (opened here, then named in the sidebar's bottom strip), renaming this one, and the
//! settings.
//!
//! The tabs of the workspace shown are always remembered in the session as they change
//! ([`Shell::remember_side`]), so the sides can simply be dropped when another comes in.

use gpui::{Context, Window};
use shile_core::session::WorkspaceId;

use super::Shell;
use crate::strings::workspaces as text;
use crate::workspaces::{self, naming};

impl Shell {
    /// Replaces the sides with those of the workspace numbered `id`, which this window now shows
    /// (already recorded in the session).
    pub fn show_workspace(&mut self, id: WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace = id;
        crate::windows::showing(window, id, cx);
        // A favorite being renamed or the palette belong to what was shown.
        self.renaming = None;
        self.palette = None;
        self.sides.clear();
        self.layout = workspaces::split_of(id, cx);
        for index in 0..self.layout.sides() {
            let plan = workspaces::side_plan(id, index, cx);
            self.add_side(plan, window, cx);
        }
        self.settle(window, cx);
    }

    /// Shows the workspace numbered `id` here, or brings forward the window that shows it.
    pub fn switch_workspace(
        &mut self,
        id: WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == self.workspace || crate::windows::bring_forward(id, cx) {
            return;
        }
        if workspaces::switch(self.workspace, id, cx) {
            self.show_workspace(id, window, cx);
        }
    }

    /// The workspace at `position` in the menu (the palette, the settings page).
    pub fn switch_to_position(
        &mut self,
        position: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = workspaces::id_at(position, cx) {
            self.switch_workspace(id, window, cx);
        }
    }

    /// Ctrl+K, W: the next workspace no window shows, going round.
    pub fn next_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = workspaces::next(self.workspace, cx) {
            self.switch_workspace(id, window, cx);
        }
    }

    /// A new workspace in this window with a new tab, its name ready to type over in the
    /// sidebar's bottom strip (the menu's "New workspace", Ctrl+K, N).
    pub fn new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = workspaces::add(cx);
        if !workspaces::switch(self.workspace, id, cx) {
            return;
        }
        self.show_workspace(id, window, cx);
        self.rename_workspace(window, cx);
    }

    /// Opens the field for typing the name of this window's workspace (the menu's "Rename",
    /// Ctrl+K, F2).
    pub fn rename_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(position) = workspaces::position_of(self.workspace, cx) else {
            return;
        };
        let shell = cx.entity().downgrade();
        let give_back = move |window: &mut Window, cx: &mut gpui::App| {
            let pane = shell
                .upgrade()
                .and_then(|shell| shell.read(cx).pane_in_use().cloned());
            if let Some(pane) = pane {
                pane.update(cx, |pane, cx| pane.focus_active(window, cx));
            }
        };
        naming::start(position, naming::Where::Sidebar, give_back, window, cx);
        cx.notify();
    }

    /// Opens the settings page on its Workspaces category, in the side in use.
    pub fn open_workspace_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.pane_in_use().cloned() {
            pane.update(cx, |pane, cx| {
                pane.open_settings_on(text::CATEGORY, window, cx)
            });
        }
    }
}
