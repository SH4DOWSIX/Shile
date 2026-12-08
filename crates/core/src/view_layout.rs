//! How a folder's items are laid out (Phase 4 task 2): as the details list, as cards with big
//! pictures (the icons view, owner's mockup G3), or as columns (task 10, the folders above and
//! inside beside the folder shown; [`crate::column_view`]), and how big the icons' pictures are.
//!
//! Both are remembered per folder like the sort order ([`crate::folder_views`]), with defaults in
//! the settings. Ctrl+mouse wheel and the status bar's slider change the size in [`IconSize::STEP`]s;
//! the View menu offers four named sizes ([`IconSize::NAMED`]).

use serde::{Deserialize, Serialize};

/// The three layouts. Stored by name (`"details"`, `"icons"`, `"columns"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// One row per item, in columns.
    #[default]
    Details,
    /// A grid of cards, each with a big picture (a thumbnail, or the file type's big icon).
    Icons,
    /// Columns side by side: the folders above, the folder shown, and what's in the folder
    /// under the cursor.
    Columns,
}

/// How big the icons view's pictures are: the width of a card's picture area, in pixels at
/// 100 % UI scale. Always a multiple of [`Self::STEP`] from [`Self::MIN`] to [`Self::MAX`];
/// stored as a plain number (another number is moved to the nearest allowed one).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct IconSize(u16);

impl IconSize {
    /// The smallest pictures.
    pub const MIN: u16 = 48;
    /// The biggest pictures.
    pub const MAX: u16 = 256;
    /// One notch of the mouse wheel or the slider.
    pub const STEP: u16 = 8;
    /// The size a folder starts with.
    pub const DEFAULT: Self = Self(112);
    /// The View menu's named sizes, smallest first.
    pub const NAMED: [(Self, &'static str); 4] = [
        (Self(64), "Small"),
        (Self(112), "Medium"),
        (Self(176), "Large"),
        (Self(256), "Extra large"),
    ];

    /// The allowed size nearest to `px` (clamped, then rounded to a step; a tie rounds up).
    pub fn new(px: u16) -> Self {
        let clamped = px.clamp(Self::MIN, Self::MAX);
        let steps = (clamped - Self::MIN + Self::STEP / 2) / Self::STEP;
        Self((Self::MIN + steps * Self::STEP).min(Self::MAX))
    }

    /// The size in pixels at 100 % UI scale.
    pub fn px(self) -> u16 {
        self.0
    }

    /// `notches` steps bigger (or smaller, if negative), staying within the limits.
    pub fn stepped(self, notches: i32) -> Self {
        let px = i32::from(self.0) + notches * i32::from(Self::STEP);
        Self::new(px.clamp(0, i32::from(u16::MAX)) as u16)
    }

    /// The name of the named size this is nearest to (for the status bar and the menu's tick).
    pub fn name(self) -> &'static str {
        self.nearest().1
    }

    /// The named size this is nearest to.
    pub fn nearest_named(self) -> Self {
        self.nearest().0
    }

    fn nearest(self) -> (Self, &'static str) {
        Self::NAMED
            .into_iter()
            .min_by_key(|(size, _)| size.0.abs_diff(self.0))
            .unwrap_or((Self::DEFAULT, "Medium"))
    }
}

impl Default for IconSize {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<u16> for IconSize {
    fn from(px: u16) -> Self {
        Self::new(px)
    }
}

impl From<IconSize> for u16 {
    fn from(size: IconSize) -> Self {
        size.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_on_the_steps_within_the_limits() {
        assert_eq!(IconSize::new(0).px(), 48);
        assert_eq!(IconSize::new(9999).px(), 256);
        assert_eq!(IconSize::new(112).px(), 112);
        // Rounded to the nearest step; halfway rounds up.
        assert_eq!(IconSize::new(115).px(), 112);
        assert_eq!(IconSize::new(116).px(), 120);
        assert_eq!(IconSize::new(255).px(), 256);
    }

    #[test]
    fn the_wheel_steps_and_stops_at_the_ends() {
        let size = IconSize::DEFAULT;
        assert_eq!(size.stepped(1).px(), 120);
        assert_eq!(size.stepped(-2).px(), 96);
        assert_eq!(size.stepped(100).px(), 256);
        assert_eq!(size.stepped(-100).px(), 48);
    }

    #[test]
    fn each_size_has_the_nearest_name() {
        assert_eq!(IconSize::new(48).name(), "Small");
        assert_eq!(IconSize::DEFAULT.name(), "Medium");
        assert_eq!(IconSize::new(184).name(), "Large");
        assert_eq!(IconSize::new(240).name(), "Extra large");
        // Every named size is an allowed size.
        for (size, _) in IconSize::NAMED {
            assert_eq!(IconSize::new(size.px()), size);
        }
    }

    #[test]
    fn stored_as_plain_values_and_mended_when_read() {
        assert_eq!(serde_json::to_string(&Layout::Icons).unwrap(), "\"icons\"");
        assert_eq!(
            serde_json::to_string(&Layout::Columns).unwrap(),
            "\"columns\""
        );
        assert_eq!(serde_json::to_string(&IconSize::new(176)).unwrap(), "176");
        let odd: IconSize = serde_json::from_str("1000").unwrap();
        assert_eq!(odd.px(), 256);
    }
}
