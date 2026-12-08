//! The tab style: how the row of tabs looks, one of ten. Only the look changes; what tabs do stays
//! the same. With it, how much the tabs that aren't open stand out ([`InactiveFill`]). The `ui` crate
//! turns both into shapes and colours (`shile_ui::tab_look`).

use serde::{Deserialize, Serialize};

/// How tabs look. Stored in the settings file by lowercase name (`"classic"`, `"floating"`, …).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabStyle {
    /// Joined to the toolbar, with an accent bar on top.
    #[default]
    Classic,
    /// Rounded all round, not touching the toolbar.
    Floating,
    /// Curving outwards into the toolbar, as in web browsers.
    Browser,
    /// Only an accent line under the open tab.
    Underline,
    /// Floating, tinted with the accent.
    Tinted,
    /// All tabs in one rounded box.
    Strip,
    /// Floating, outlines only.
    Outline,
    /// Round ends, filled with the accent.
    Solid,
    /// Leaning sides that fit together.
    Slanted,
    /// Square and full height, with lines between.
    Blocks,
}

impl TabStyle {
    /// Every style, in the order the settings page offers them.
    pub const ALL: [Self; 10] = [
        Self::Classic,
        Self::Floating,
        Self::Browser,
        Self::Underline,
        Self::Tinted,
        Self::Strip,
        Self::Outline,
        Self::Solid,
        Self::Slanted,
        Self::Blocks,
    ];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Floating => "Floating",
            Self::Browser => "Browser",
            Self::Underline => "Underline",
            Self::Tinted => "Tinted",
            Self::Strip => "Strip",
            Self::Outline => "Outline",
            Self::Solid => "Solid",
            Self::Slanted => "Slanted",
            Self::Blocks => "Blocks",
        }
    }
}

/// How much the background of the tabs that aren't open shows, as a percentage: 0 is not at all, 100
/// the most that keeps their names readable. Stored in the settings file as a plain number; one over
/// 100 counts as 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
pub struct InactiveFill(u8);

impl InactiveFill {
    /// The most.
    pub const MAX: u8 = 100;
    /// How far apart the settings page's choices are.
    pub const STEP: u8 = 5;

    /// `percent`, or the most if that's less.
    pub fn from_percent(percent: u8) -> Self {
        Self(percent.min(Self::MAX))
    }

    /// As a percentage.
    pub fn percent(self) -> u8 {
        self.0
    }

    /// As a share of the most: 0 to 1.
    pub fn share(self) -> f32 {
        f32::from(self.0) / f32::from(Self::MAX)
    }

    /// As shown to the user, such as "15 %".
    pub fn label(self) -> String {
        format!("{} %", self.0)
    }
}

impl Default for InactiveFill {
    /// Barely there (owner).
    fn default() -> Self {
        Self(15)
    }
}

impl From<u8> for InactiveFill {
    fn from(percent: u8) -> Self {
        Self::from_percent(percent)
    }
}

impl From<InactiveFill> for u8 {
    fn from(fill: InactiveFill) -> Self {
        fill.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_is_the_default() {
        assert_eq!(TabStyle::default(), TabStyle::Classic);
        assert_eq!(TabStyle::ALL[0], TabStyle::Classic);
    }

    #[test]
    fn the_inactive_fill_is_a_number_up_to_100() {
        let read = |text: &str| serde_json::from_str::<InactiveFill>(text).ok();
        assert_eq!(read("40"), Some(InactiveFill::from_percent(40)));
        assert_eq!(read("0").map(InactiveFill::share), Some(0.));
        assert_eq!(read("250").map(InactiveFill::share), Some(1.));
        assert_eq!(read("-3"), None);
        let stored = serde_json::to_string(&InactiveFill::default()).ok();
        assert_eq!(stored.as_deref(), Some("15"));
        assert_eq!(InactiveFill::default().percent() % InactiveFill::STEP, 0);
    }

    #[test]
    fn styles_are_stored_by_their_name() {
        for style in TabStyle::ALL {
            let stored = serde_json::to_string(&style).unwrap_or_default();
            assert_eq!(stored, format!("\"{}\"", style.label().to_lowercase()));
        }
    }
}
