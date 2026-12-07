//! Where the window was, and whether that place can still be seen.
//!
//! Positions are in the same logical pixels GPUI uses (before Windows' display scaling). A window
//! is only put back where it was if its title bar would still be on a screen, enough to grab with
//! the mouse; otherwise it opens centred at its remembered size.

use serde::{Deserialize, Serialize};

/// A rectangle on the desktop, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The window's size and position, as remembered.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// The window when not maximised (also its size to come back to after a maximised start).
    #[serde(flatten)]
    pub area: Area,
    #[serde(default)]
    pub maximized: bool,
}

/// How much of the title bar must be on a screen: a strip this tall…
const TITLE_STRIP: f32 = 32.0;
/// …of which at least this much must show, across and down.
const MIN_VISIBLE_WIDTH: f32 = 120.0;
const MIN_VISIBLE_HEIGHT: f32 = 16.0;
/// A remembered size smaller than this is treated as broken.
const MIN_SIZE: f32 = 100.0;
/// Nor larger than this (a sign of a bad value, not a real window).
const MAX_SIZE: f32 = 100_000.0;

impl Area {
    /// Whether the numbers make a usable window: finite, with a sensible size.
    pub fn is_sane(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|n| n.is_finite())
            && (MIN_SIZE..=MAX_SIZE).contains(&self.width)
            && (MIN_SIZE..=MAX_SIZE).contains(&self.height)
    }

    /// How much of `self` and `other` overlap, across and down (zero if they don't).
    fn overlap(&self, other: &Area) -> (f32, f32) {
        let across = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let down = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        (across.max(0.0), down.max(0.0))
    }
}

impl WindowPlacement {
    /// Whether the window can go back where it was: its numbers are usable and enough of its
    /// title bar would be on one of `screens` to grab it.
    pub fn fits_on(&self, screens: &[Area]) -> bool {
        if !self.area.is_sane() {
            return false;
        }
        let title = Area {
            height: TITLE_STRIP,
            ..self.area
        };
        screens.iter().any(|screen| {
            let (across, down) = title.overlap(screen);
            across >= MIN_VISIBLE_WIDTH && down >= MIN_VISIBLE_HEIGHT
        })
    }
}
