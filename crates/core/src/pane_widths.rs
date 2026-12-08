//! How wide the sidebar and the preview pane are, in design pixels (at 100 % UI scale). The user
//! drags their edges; both are kept in the settings, the same in every window.
//!
//! What's kept is what the user chose. A window too narrow for it draws less
//! ([`PaneWidths::sidebar_in`], [`PaneWidths::preview_in`]) and goes back to it when there's room.

use serde::{Deserialize, Serialize};

/// One of the two panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePane {
    /// The sidebar, at the window's left.
    Sidebar,
    /// The preview pane, at the window's right.
    Preview,
}

impl SidePane {
    /// The narrowest, usual and widest it can be.
    const fn limits(self) -> (u16, u16, u16) {
        match self {
            Self::Sidebar => (160, 220, 560),
            Self::Preview => (220, 290, 800),
        }
    }

    /// How wide it is until the user changes it.
    pub const fn usual(self) -> u16 {
        self.limits().1
    }

    fn clamp(self, width: u16) -> u16 {
        let (min, _, max) = self.limits();
        width.clamp(min, max)
    }
}

/// The widths the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneWidths {
    sidebar: u16,
    preview: u16,
}

impl Default for PaneWidths {
    fn default() -> Self {
        Self {
            sidebar: SidePane::Sidebar.usual(),
            preview: SidePane::Preview.usual(),
        }
    }
}

impl PaneWidths {
    /// The least a window keeps for the list, however wide the panes were dragged.
    const LEAST_LIST: f32 = 400.;

    /// The widths with `pane` made `width` wide (as near as it can be).
    #[must_use]
    pub fn with(mut self, pane: SidePane, width: f32) -> Self {
        // Clamped to a u16's range first, so the cast can't go wrong.
        let width = pane.clamp(width.round().clamp(0., f32::from(u16::MAX)) as u16);
        match pane {
            SidePane::Sidebar => self.sidebar = width,
            SidePane::Preview => self.preview = width,
        }
        self
    }

    /// How wide the sidebar is in a window `window` wide: as chosen, or less where the list would
    /// have no room (never less than usual for that reason).
    pub fn sidebar_in(self, window: f32) -> f32 {
        let room = (window - Self::LEAST_LIST).max(f32::from(SidePane::Sidebar.usual()));
        f32::from(SidePane::Sidebar.clamp(self.sidebar)).min(room)
    }

    /// How wide the preview pane is in a window `window` wide, beside the sidebar and a list whose
    /// columns take `columns`. `None` when it has no room beside them. Up to its usual width it
    /// leaves the columns alone; dragged wider than that, the list gives way (it scrolls sideways).
    pub fn preview_in(self, window: f32, columns: f32) -> Option<f32> {
        let (min, usual, _) = SidePane::Preview.limits();
        let beside_sidebar = window - self.sidebar_in(window);
        let spare = beside_sidebar - columns;
        if spare < f32::from(min) {
            return None;
        }
        let chosen = SidePane::Preview.clamp(self.preview);
        let room = if chosen > usual {
            spare.max(beside_sidebar - Self::LEAST_LIST)
        } else {
            spare
        };
        Some(f32::from(chosen).min(room))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_dragged_width_stays_within_its_limits() {
        let usual = PaneWidths::default();
        let sidebar = |width: f32| usual.with(SidePane::Sidebar, width);
        assert!(near(usual.sidebar_in(2000.), 220.));
        assert!(near(sidebar(340.4).sidebar_in(2000.), 340.));
        assert!(near(sidebar(-50.).sidebar_in(2000.), 160.));
        assert!(near(sidebar(1e9).sidebar_in(2000.), 560.));
        // Each has its own.
        assert_eq!(sidebar(340.).preview_in(2000., 700.), Some(290.));
    }

    #[test]
    fn a_narrow_window_keeps_room_for_the_list() {
        let wide = PaneWidths::default().with(SidePane::Sidebar, 500.);
        assert!(near(wide.sidebar_in(800.), 400.));
        assert!(near(wide.sidebar_in(500.), 220.));
        assert!(near(wide.sidebar_in(1200.), 500.), "back once there's room");
    }

    #[test]
    fn the_preview_gives_way_then_goes() {
        let usual = PaneWidths::default();
        assert_eq!(usual.preview_in(1300., 700.), Some(290.));
        assert_eq!(usual.preview_in(1170., 700.), Some(250.), "columns whole");
        assert_eq!(usual.preview_in(1139., 700.), None);
        // Dragged wide, the list gives way, down to its least.
        let wide = usual.with(SidePane::Preview, 600.);
        assert_eq!(wide.preview_in(1300., 700.), Some(600.));
        assert_eq!(wide.preview_in(1200., 700.), Some(580.));
        assert_eq!(wide.preview_in(1139., 700.), None);
    }

    #[test]
    fn a_hand_edited_width_is_clamped_and_a_missing_one_is_usual() {
        let read: PaneWidths = serde_json::from_str(r#"{"sidebar":9000}"#).expect("widths");
        assert!(near(read.sidebar_in(5000.), 560.));
        assert_eq!(read.preview_in(5000., 700.), Some(290.));
    }
}
