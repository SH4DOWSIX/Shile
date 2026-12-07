//! The tab extras (Phase 2 task 3): pin and unpin, duplicate, move by dragging, close other tabs
//! or those to the right, and reopen closed tabs (Ctrl+Shift+T, the last 20).
//!
//! The rules (where tabs go, what stays pinned) are [`shile_core::tabs`]'s; this file applies them
//! to the side's tabs and keeps the keyboard in the right place afterwards.

use gpui::{Context, Window};
use shile_core::tabs::closed::ClosedTab;

use super::{Content, Pane, Reopen, TabId};

/// What the right-click menu of a tab may offer.
pub struct TabMenuFacts {
    pub pinned: bool,
    /// Only folder tabs can be duplicated (there's one settings tab per side).
    pub can_duplicate: bool,
    /// Whether "Close other tabs" would close anything.
    pub others_to_close: bool,
    /// Whether "Close tabs to the right" would close anything.
    pub right_to_close: bool,
    pub can_reopen: bool,
}

impl Pane {
    /// What the menu of tab `id` may offer, or `None` if it has closed meanwhile.
    pub fn menu_facts(&self, id: TabId) -> Option<TabMenuFacts> {
        let index = self.index_of(id)?;
        let tab = self.tabs.get(index)?;
        let pinned = self.tabs.is_pinned(index);
        let unpinned = self.tabs.len() - self.tabs.pinned_count();
        let unpinned_after = self.tabs.len() - (index + 1).max(self.tabs.pinned_count());
        Some(TabMenuFacts {
            pinned,
            can_duplicate: matches!(tab.content, Content::Folder(_)),
            others_to_close: unpinned > usize::from(!pinned),
            right_to_close: unpinned_after > 0,
            can_reopen: !self.closed.is_empty(),
        })
    }

    /// Pins or unpins tab `id`.
    pub fn set_pinned(&mut self, id: TabId, pinned: bool, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if pinned {
            self.tabs.pin(index);
        } else {
            self.tabs.unpin(index);
        }
        cx.notify();
    }

    /// Opens a copy of folder tab `id` just after it, with the same Back/Forward history, and
    /// chooses it. The copy isn't pinned.
    pub fn duplicate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let Some(Content::Folder(view)) = self.tabs.get(index).map(|tab| &tab.content) else {
            return;
        };
        let history = view.read(cx).history().clone();
        let tab = Self::folder_tab(history, &self.role, window, cx);
        self.tabs.insert(index + 1, tab, false);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Moves tab `id` to position `to` (dropped on the tab there), within its own group.
    pub fn move_tab(&mut self, id: TabId, to: usize, cx: &mut Context<Self>) {
        if let Some(from) = self.index_of(id) {
            self.tabs.move_tab(from, to);
            cx.notify();
        }
    }

    /// Moves tab `id` to the end of its group (dropped on the empty part of the row).
    pub fn move_tab_to_end(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.move_tab(id, usize::MAX, cx);
    }

    /// Closes every unpinned tab except `id`, which is chosen ("Close other tabs").
    pub fn close_others(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(id) {
            let removed = self.tabs.close_others(index);
            self.remember_closed(removed, window, cx);
        }
    }

    /// Closes the unpinned tabs to the right of `id` ("Close tabs to the right").
    pub fn close_to_right(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of(id) {
            let removed = self.tabs.close_to_right(index);
            self.remember_closed(removed, window, cx);
        }
    }

    /// Brings back the most recently closed tab where it was, with its history (Ctrl+Shift+T).
    /// A closed settings tab just goes to the settings tab if one has been opened since.
    pub fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ClosedTab {
            position,
            pinned,
            state,
        }) = self.closed.pop()
        else {
            return;
        };
        self.bring_back(state, position, pinned, window, cx);
    }

    /// Puts a tab with `state` at `position` (kept within its group: pinned or not) and chooses
    /// it. A settings tab just goes to the settings tab if this side already has one.
    pub(super) fn bring_back(
        &mut self,
        state: Reopen,
        position: usize,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match state {
            Reopen::Folder(history) => Self::folder_tab(history, &self.role, window, cx),
            Reopen::Settings => {
                if self
                    .tabs
                    .position(|tab| matches!(tab.content, Content::Settings(_)))
                    .is_some()
                {
                    self.open_settings(window, cx);
                    return;
                }
                Self::settings_tab(&self.role, window, cx)
            }
        };
        self.tabs.insert(position, tab, pinned);
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Keeps tabs closed together for Ctrl+Shift+T, and puts the keyboard in the tab now chosen.
    fn remember_closed(
        &mut self,
        removed: Vec<(usize, super::Tab)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if removed.is_empty() {
            return;
        }
        let removed = removed
            .into_iter()
            .map(|(position, tab)| (position, tab.reopen(cx)))
            .collect();
        self.closed.push_all(removed);
        self.focus_active(window, cx);
        cx.notify();
    }
}
