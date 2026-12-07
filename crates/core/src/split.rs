//! Split view (Phase 2 task 5): the window shows one side, or two side by side (left | right) or
//! stacked (top / bottom), each side with its own tabs.
//!
//! [`SplitLayout`] is the part that's plain rules and is remembered in the session: whether the
//! window is split, which way, how much room the first side gets (the divider's place), and which
//! side is in use. The corner button cycles One side → Left | Right → Top / Bottom → One side
//! ([`SplitLayout::cycle`]); Ctrl+\ switches the split on and off, keeping its direction
//! ([`SplitLayout::toggle`]). The divider can't squeeze a side below a minimum size
//! ([`SplitLayout::first_size`], [`SplitLayout::fraction_at`]).

use serde::{Deserialize, Serialize};

use crate::lenient::lenient;

/// Which way the window is split.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Two sides next to each other.
    #[default]
    LeftRight,
    /// One side above the other.
    TopBottom,
}

/// What the window shows, as the corner button names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitMode {
    One,
    LeftRight,
    TopBottom,
}

/// The first side's share of the room when nothing else is known: half.
pub const EVEN: f32 = 0.5;

/// Whether and how the window is split. Stored in the session.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitLayout {
    /// Whether there are two sides.
    #[serde(deserialize_with = "lenient")]
    pub on: bool,
    /// Which way (kept while the split is off, for next time).
    #[serde(deserialize_with = "lenient")]
    pub orientation: Orientation,
    /// The first side's share of the room, 0–1. Read through [`SplitLayout::fraction`], which
    /// repairs a value that makes no sense.
    #[serde(deserialize_with = "lenient")]
    pub fraction: f32,
    /// The side in use: 0 (left or top) or 1. Read through [`SplitLayout::in_use`].
    #[serde(deserialize_with = "lenient")]
    pub in_use: usize,
}

impl Default for SplitLayout {
    fn default() -> Self {
        Self {
            on: false,
            orientation: Orientation::LeftRight,
            fraction: EVEN,
            in_use: 0,
        }
    }
}

impl SplitLayout {
    /// What the window shows now.
    pub fn mode(&self) -> SplitMode {
        match (self.on, self.orientation) {
            (false, _) => SplitMode::One,
            (true, Orientation::LeftRight) => SplitMode::LeftRight,
            (true, Orientation::TopBottom) => SplitMode::TopBottom,
        }
    }

    /// How many sides the window has.
    pub fn sides(&self) -> usize {
        if self.on { 2 } else { 1 }
    }

    /// The side in use, always one that exists.
    pub fn in_use(&self) -> usize {
        if self.on { self.in_use.min(1) } else { 0 }
    }

    /// The first side's share of the room. A stored value that isn't a sensible share (not a
    /// number, or leaving a side almost nothing) gives an even split.
    pub fn fraction(&self) -> f32 {
        if self.fraction.is_finite() && (0.05..=0.95).contains(&self.fraction) {
            self.fraction
        } else {
            EVEN
        }
    }

    /// The corner button: One side → Left | Right → Top / Bottom → One side.
    pub fn cycle(&mut self) {
        match self.mode() {
            SplitMode::One => {
                self.on = true;
                self.orientation = Orientation::LeftRight;
            }
            SplitMode::LeftRight => self.orientation = Orientation::TopBottom,
            SplitMode::TopBottom => self.on = false,
        }
        self.after_change();
    }

    /// Ctrl+\: split or unsplit, keeping the direction used last.
    pub fn toggle(&mut self) {
        self.on = !self.on;
        self.after_change();
    }

    /// Two sides next to each other, whatever it was; the side in use stays so.
    pub fn side_by_side(&mut self) {
        let in_use = self.in_use();
        self.on = true;
        self.orientation = Orientation::LeftRight;
        self.in_use = in_use;
    }

    /// One side closed (its last tab was closed): the window is no longer split, and the side
    /// left is in use.
    pub fn side_closed(&mut self) {
        self.on = false;
        self.after_change();
    }

    /// Chooses the side in use (ignored for a side that doesn't exist).
    pub fn use_side(&mut self, side: usize) {
        if side < self.sides() {
            self.in_use = side;
        }
    }

    /// Puts the divider back in the middle.
    pub fn reset_divider(&mut self) {
        self.fraction = EVEN;
    }

    fn after_change(&mut self) {
        // A new split starts with the first side in use; unsplit, only the first side is left.
        self.in_use = 0;
    }

    /// How long the first side is, in pixels, when the two sides share `room` (the divider not
    /// counted): its share, but leaving each side at least `min_side` if the room allows, and an
    /// even split if it doesn't.
    pub fn first_size(&self, room: f32, min_side: f32) -> f32 {
        let room = room.max(0.);
        if room < 2. * min_side {
            return room * EVEN;
        }
        (room * self.fraction()).clamp(min_side, room - min_side)
    }

    /// Moves the divider to `at` pixels from the start of the room (where the mouse is while
    /// dragging), keeping each side at least `min_side` long. Returns whether it moved.
    pub fn fraction_at(&mut self, at: f32, room: f32, min_side: f32) -> bool {
        if !(room.is_finite() && at.is_finite()) || room < 2. * min_side || room <= 0. {
            return false;
        }
        let fraction = at.clamp(min_side, room - min_side) / room;
        let moved = (fraction - self.fraction).abs() > f32::EPSILON;
        self.fraction = fraction;
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_as_one_side_split_evenly() {
        let layout = SplitLayout::default();
        assert_eq!(layout.mode(), SplitMode::One);
        assert_eq!(layout.sides(), 1);
        assert_eq!(layout.in_use(), 0);
        assert_eq!(layout.fraction(), EVEN);
    }

    #[test]
    fn the_corner_button_cycles_through_the_three_layouts() {
        let mut layout = SplitLayout::default();
        layout.cycle();
        assert_eq!(layout.mode(), SplitMode::LeftRight);
        layout.cycle();
        assert_eq!(layout.mode(), SplitMode::TopBottom);
        layout.cycle();
        assert_eq!(layout.mode(), SplitMode::One);
        layout.cycle();
        assert_eq!(layout.mode(), SplitMode::LeftRight);
    }

    #[test]
    fn the_shortcut_keeps_the_direction_used_last() {
        let mut layout = SplitLayout::default();
        layout.toggle();
        assert_eq!(layout.mode(), SplitMode::LeftRight);
        layout.cycle(); // now top / bottom
        layout.toggle();
        assert_eq!(layout.mode(), SplitMode::One);
        layout.toggle();
        assert_eq!(layout.mode(), SplitMode::TopBottom);
    }

    #[test]
    fn the_side_in_use_always_exists() {
        let mut layout = SplitLayout::default();
        layout.use_side(1);
        assert_eq!(layout.in_use(), 0, "no second side yet");
        layout.toggle();
        layout.use_side(1);
        assert_eq!(layout.in_use(), 1);
        layout.side_closed();
        assert_eq!(layout.mode(), SplitMode::One);
        assert_eq!(layout.in_use(), 0);
        // A hand-edited file may say anything.
        let odd = SplitLayout {
            on: true,
            in_use: 7,
            ..SplitLayout::default()
        };
        assert_eq!(odd.in_use(), 1);
    }

    #[test]
    fn a_new_split_starts_on_the_first_side() {
        let mut layout = SplitLayout::default();
        layout.toggle();
        layout.use_side(1);
        layout.cycle();
        assert_eq!(layout.in_use(), 0);
    }

    #[test]
    fn the_divider_leaves_each_side_its_minimum() {
        let mut layout = SplitLayout::default();
        assert_eq!(layout.first_size(1000., 300.), 500.);
        layout.fraction = 0.1;
        assert_eq!(layout.first_size(1000., 300.), 300.);
        layout.fraction = 0.9;
        assert_eq!(layout.first_size(1000., 300.), 700.);
        // Too little room for both minimums: share it evenly.
        assert_eq!(layout.first_size(500., 300.), 250.);
        assert_eq!(layout.first_size(-10., 300.), 0.);
    }

    #[test]
    fn dragging_the_divider_follows_the_mouse_within_limits() {
        let mut layout = SplitLayout::default();
        assert!(layout.fraction_at(400., 1000., 300.));
        assert!((layout.fraction() - 0.4).abs() < 1e-6);
        assert!(
            !layout.fraction_at(400., 1000., 300.),
            "same place: no change"
        );
        layout.fraction_at(50., 1000., 300.);
        assert!((layout.fraction() - 0.3).abs() < 1e-6);
        layout.fraction_at(990., 1000., 300.);
        assert!((layout.fraction() - 0.7).abs() < 1e-6);
        // No room to move in, or nonsense positions: nothing happens.
        assert!(!layout.fraction_at(100., 500., 300.));
        assert!(!layout.fraction_at(f32::NAN, 1000., 300.));
        assert!((layout.fraction() - 0.7).abs() < 1e-6);
        layout.reset_divider();
        assert_eq!(layout.fraction(), EVEN);
    }

    #[test]
    fn a_nonsense_share_reads_as_even() {
        for odd in [f32::NAN, f32::INFINITY, -1., 0., 1., 3.] {
            let layout = SplitLayout {
                fraction: odd,
                ..SplitLayout::default()
            };
            assert_eq!(layout.fraction(), EVEN, "{odd}");
        }
    }

    #[test]
    fn reads_forgivingly() {
        let read = |json: &str| serde_json::from_str::<SplitLayout>(json).unwrap_or_default();
        let layout = read(r#"{"on": true, "orientation": "top_bottom", "fraction": 0.3}"#);
        assert_eq!(layout.mode(), SplitMode::TopBottom);
        assert!((layout.fraction() - 0.3).abs() < 1e-6);
        // An unknown direction (from a newer version) resets only that value.
        let layout = read(r#"{"on": true, "orientation": "diagonal", "fraction": 0.3}"#);
        assert_eq!(layout.mode(), SplitMode::LeftRight);
        assert!((layout.fraction() - 0.3).abs() < 1e-6);
        let layout = read(r#"{"on": "yes"}"#);
        assert_eq!(layout.mode(), SplitMode::One);
    }
}
