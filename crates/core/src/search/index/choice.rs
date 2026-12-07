//! What the user chose for the whole-PC name index (Phase 5 task 5): whether it's on (off until
//! they turn it on in Settings ▸ Search, task 5c) and which internal drives they left out (a tick
//! per drive; a drive added later is covered until unticked). Kept in the settings file.

use serde::{Deserialize, Serialize};

use crate::lenient::lenient;

/// The index's switch and drive ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexChoice {
    /// The index is built, kept and used.
    #[serde(deserialize_with = "lenient")]
    pub on: bool,
    /// Drive letters the user unticked, uppercase.
    #[serde(deserialize_with = "lenient")]
    pub left_out: Vec<char>,
}

impl IndexChoice {
    /// The drives to index out of the PC's `internal` ones: all of them but those left out, none
    /// while the index is off.
    pub fn drives(&self, internal: &[char]) -> Vec<char> {
        if !self.on {
            return Vec::new();
        }
        internal
            .iter()
            .map(char::to_ascii_uppercase)
            .filter(|letter| !self.left_out.iter().any(|l| l.eq_ignore_ascii_case(letter)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_covers_nothing() {
        assert!(IndexChoice::default().drives(&['C', 'D']).is_empty());
    }

    #[test]
    fn on_covers_every_drive_but_those_left_out() {
        let choice = IndexChoice {
            on: true,
            left_out: vec!['f'],
        };
        assert_eq!(choice.drives(&['C', 'D', 'F', 'G']), ['C', 'D', 'G']);
    }

    #[test]
    fn reads_forgivingly() {
        let read: IndexChoice =
            serde_json::from_str(r#"{"on": "yes", "left_out": ["E"]}"#).unwrap_or_default();
        assert_eq!(
            read,
            IndexChoice {
                on: false,
                left_out: vec!['E'],
            }
        );
    }
}
