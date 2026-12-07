//! UI scale (Phase 2 task 13c): how big Shile draws everything (text, icons, rows, bars), from
//! 80 % to 150 % in steps of 10. Unlike row density, every size changes together. The `ui` crate
//! turns the scale into the window's rem size.

use serde::{Deserialize, Serialize};

/// How big everything is drawn, as a percentage. Always one of [`UiScale::STEPS`]. Stored in the
/// settings file as a plain number, such as `110`; another number is moved to the nearest step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct UiScale(u16);

impl UiScale {
    /// Every scale offered, smallest first (the order menus list them in).
    pub const STEPS: [u16; 8] = [80, 90, 100, 110, 120, 130, 140, 150];
    /// The design's own size.
    pub const NORMAL: Self = Self(100);

    /// The step nearest to `percent` (a tie goes to the smaller one).
    pub fn from_percent(percent: u16) -> Self {
        let nearest = Self::STEPS
            .into_iter()
            .min_by_key(|step| step.abs_diff(percent))
            .unwrap_or(100);
        Self(nearest)
    }

    /// The scale as a percentage.
    pub fn percent(self) -> u16 {
        self.0
    }

    /// The scale as a factor (1.0 is 100 %).
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }

    /// The name shown to the user, such as "110 %".
    pub fn label(self) -> String {
        format!("{} %", self.0)
    }

    /// The scale whose [`label`](Self::label) is `label` (a drop-down hands back the label).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::all().find(|scale| scale.label() == label)
    }

    /// Every scale offered, smallest first.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::STEPS.into_iter().map(Self)
    }

    /// One step bigger, or the same at the biggest.
    pub fn bigger(self) -> Self {
        Self::all().find(|s| s.0 > self.0).unwrap_or(self)
    }

    /// One step smaller, or the same at the smallest.
    pub fn smaller(self) -> Self {
        Self::all().filter(|s| s.0 < self.0).last().unwrap_or(self)
    }
}

impl Default for UiScale {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl From<u16> for UiScale {
    fn from(percent: u16) -> Self {
        Self::from_percent(percent)
    }
}

impl From<UiScale> for u16 {
    fn from(scale: UiScale) -> Self {
        scale.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_is_the_default() {
        assert_eq!(UiScale::default().percent(), 100);
        assert!((UiScale::default().factor() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn other_numbers_move_to_the_nearest_step() {
        assert_eq!(UiScale::from_percent(125).percent(), 120);
        assert_eq!(UiScale::from_percent(127).percent(), 130);
        assert_eq!(UiScale::from_percent(10).percent(), 80);
        assert_eq!(UiScale::from_percent(400).percent(), 150);
        assert_eq!(UiScale::from_percent(110).percent(), 110);
    }

    #[test]
    fn bigger_and_smaller_stop_at_the_ends() {
        assert_eq!(UiScale::NORMAL.bigger().percent(), 110);
        assert_eq!(UiScale::NORMAL.smaller().percent(), 90);
        let biggest = UiScale::from_percent(150);
        let smallest = UiScale::from_percent(80);
        assert_eq!(biggest.bigger(), biggest);
        assert_eq!(smallest.smaller(), smallest);
    }

    #[test]
    fn labels_lead_back_to_their_scale() {
        for scale in UiScale::all() {
            assert_eq!(UiScale::from_label(&scale.label()), Some(scale));
        }
        assert_eq!(UiScale::NORMAL.label(), "100 %");
        assert_eq!(UiScale::from_label("115 %"), None);
    }

    #[test]
    fn stored_as_a_number_and_snapped_when_read() {
        let json = serde_json::to_string(&UiScale::from_percent(140)).unwrap_or_default();
        assert_eq!(json, "140");
        let read: UiScale = serde_json::from_str("133").unwrap_or_default();
        assert_eq!(read.percent(), 130);
    }
}
