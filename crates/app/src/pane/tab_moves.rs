//! A tab moving to another window (Phase 2 task 15b): what a side hands over, and how a side
//! takes in a tab dropped on it.
//!
//! A tab doesn't travel as it is: the window it goes to opens its own copy, carrying on from the
//! same Back/Forward history (as Duplicate does), pinned if it was pinned. The copy is made first
//! and the original closed only once it exists, so a tab is never lost on the way. The original
//! isn't remembered for Ctrl+Shift+T: it moved, it didn't close. The settings page moves too;
//! dropped on a side that already has one, that side just goes to its own.
//!
//! [`crate::tab_moving`] decides where a dragged tab goes; this file does the side's part.

use gpui::{App, Context, Pixels, Point, Window};
use shile_core::tabs::{self, Close};

use super::{Pane, PaneEvent, Reopen, TabId};

/// A tab on its way to another window: what it showed, and whether it was pinned.
pub struct MovedTab {
    state: Reopen,
    pinned: bool,
}

impl Pane {
    /// A side holding just `moved` (a tab dragged out into a new window).
    pub fn holding(
        moved: MovedTab,
        role: super::role::SideRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let role = std::rc::Rc::new(std::cell::Cell::new(role));
        let tab = match moved.state {
            Reopen::Folder(history) => Self::folder_tab(history, &role, window, cx),
            Reopen::Settings => Self::settings_tab(&role, window, cx),
        };
        let mut tabs = tabs::Tabs::new(tab);
        if moved.pinned {
            tabs.pin(0);
        }
        Self::with_tabs(tabs, role, window, cx)
    }

    /// What tab `id` would take to another window, or `None` if it has closed meanwhile. The tab
    /// stays here until [`Pane::moved_away`].
    pub fn moving_out(&self, id: TabId, cx: &App) -> Option<MovedTab> {
        let index = self.index_of(id)?;
        let tab = self.tabs.get(index)?;
        Some(MovedTab {
            state: tab.reopen(cx),
            pinned: self.tabs.is_pinned(index),
        })
    }

    /// Tab `id` now lives in another window: it goes from here without being remembered as
    /// closed. If it was the only one, the side says it's empty ([`PaneEvent::Emptied`]).
    pub fn moved_away(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        let was_active = index == self.tabs.active_index();
        match self.tabs.close(index) {
            Close::Closed(_) => {
                if was_active {
                    self.focus_active(window, cx);
                }
                cx.notify();
            }
            Close::WasLast => cx.emit(PaneEvent::Emptied),
            Close::NoSuchTab => {}
        }
    }

    /// Takes in a tab dragged from another window, at `position` (kept within its group), and
    /// chooses it.
    pub fn take_in(
        &mut self,
        moved: MovedTab,
        position: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bring_back(moved.state, position, moved.pinned, window, cx);
    }

    /// If `point` (in the window) is over this side's tab row: the row's left edge, and where
    /// among the tabs a tab dropped there goes. "Over" is generous: anywhere from the row's left
    /// edge rightwards, from the top of the title bar's height above it down to its bottom.
    pub fn drop_place(&self, point: Point<Pixels>) -> Option<(Pixels, usize)> {
        let row = self.strip_row.get()?;
        let over = point.x >= row.left()
            && point.y <= row.bottom()
            && point.y >= row.top() - row.size.height;
        if !over {
            return None;
        }
        // The scroll handle knows where each tab was laid out, before the row's scrolling.
        let scroll = &self.tab_scroll;
        let shift = scroll.offset().x;
        let middles: Vec<f32> = (0..scroll.children_count())
            .filter_map(|index| scroll.bounds_for_item(index))
            .map(|tab| f32::from(tab.center().x + shift))
            .collect();
        Some((row.left(), tabs::drop_index(&middles, point.x.into())))
    }
}
