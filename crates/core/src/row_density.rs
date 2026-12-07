//! Row density (Phase 2 task 13): how tightly the file list's rows are packed, Compact, Standard
//! or Comfortable. Only the list's row spacing changes; text and icons keep their size (that's
//! what UI scale is for). The `ui` crate turns a density into a row height.

use serde::{Deserialize, Serialize};

/// How tightly the file list's rows are packed. Stored in the settings file as `"compact"`,
/// `"standard"` or `"comfortable"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowDensity {
    /// Short rows: more items on screen.
    Compact,
    /// The design's own spacing.
    #[default]
    Standard,
    /// Taller rows: easier to read and to click.
    Comfortable,
}

impl RowDensity {
    /// Every choice, tightest first (the order menus list them in).
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Comfortable];

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Comfortable => "Comfortable",
        }
    }

    /// The choice whose [`label`](Self::label) is `label` (a drop-down hands back the label).
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.label() == label)
    }

    /// The next choice, going round: Compact → Standard → Comfortable → Compact.
    pub fn next(self) -> Self {
        match self {
            Self::Compact => Self::Standard,
            Self::Standard => Self::Comfortable,
            Self::Comfortable => Self::Compact,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_is_the_default() {
        assert_eq!(RowDensity::default(), RowDensity::Standard);
    }

    #[test]
    fn next_goes_round_every_choice() {
        let mut seen = vec![RowDensity::Compact];
        let mut d = RowDensity::Compact.next();
        while d != RowDensity::Compact {
            seen.push(d);
            d = d.next();
        }
        assert_eq!(seen, RowDensity::ALL);
    }

    #[test]
    fn labels_lead_back_to_their_choice() {
        for d in RowDensity::ALL {
            assert_eq!(RowDensity::from_label(d.label()), Some(d));
        }
        assert_eq!(RowDensity::from_label("Roomy"), None);
    }

    #[test]
    fn stored_by_lowercase_name() {
        assert_eq!(
            serde_json::to_string(&RowDensity::Comfortable).unwrap_or_default(),
            r#""comfortable""#
        );
    }
}
