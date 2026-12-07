//! `size:` in search text: which file sizes a search accepts.
//!
//! Forms: `>10mb`, `>=10mb`, `<1kb`, `<=1kb`, `=0`, a bare size (exactly that many bytes once
//! rounded to its unit, so `size:3mb` finds a 3.0 MB file), a range `1mb..10mb` (either end may be
//! left out), or a size word. Units are bytes, `kb`, `mb`, `gb`, `tb` (or just `k`, `m`, `g`, `t`;
//! 1 KB = 1024 bytes, as Windows counts), with decimals allowed (`1.5gb`). The size words are the
//! same groups the list is grouped by ([`SizeGroup`]): `empty`, `tiny`, `small`, `medium`,
//! `large`, `huge`, `gigantic`, so `size:tiny` finds what the "Tiny" heading holds.
//!
//! Folders have no size here (their measured sizes come later and may be partial), so a search
//! with `size:` lists files only.

use crate::grouping::SizeGroup;

/// The sizes a `size:` filter accepts: from `min` to `max` bytes, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizeRange {
    pub min: u64,
    pub max: u64,
}

impl SizeRange {
    /// Whether a file of `bytes` is accepted.
    pub fn accepts(self, bytes: u64) -> bool {
        (self.min..=self.max).contains(&bytes)
    }

    /// The range written after `size:`, or `None` when it isn't understood.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        if let Some(range) = group_range(&text) {
            return Some(range);
        }
        if let Some((low, high)) = text.split_once("..") {
            if low.is_empty() && high.is_empty() {
                return None;
            }
            let min = if low.is_empty() { 0 } else { amount(low)?.0 };
            let max = if high.is_empty() {
                u64::MAX
            } else {
                let (bytes, unit) = amount(high)?;
                // "..10mb" takes in everything that shows as 10 MB.
                bytes.saturating_add(unit / 2)
            };
            return (min <= max).then_some(Self { min, max });
        }
        let (op, rest) = ["<=", ">=", "<", ">", "="]
            .iter()
            .find_map(|op| text.strip_prefix(op).map(|rest| (*op, rest)))
            .unwrap_or(("", text.as_str()));
        let (bytes, unit) = amount(rest)?;
        Some(match op {
            ">" => Self {
                min: bytes.saturating_add(1),
                max: u64::MAX,
            },
            ">=" => Self {
                min: bytes,
                max: u64::MAX,
            },
            "<" => Self {
                min: 0,
                max: bytes.checked_sub(1)?,
            },
            "<=" => Self { min: 0, max: bytes },
            // A bare size or `=`: what shows as that size, rounded to its unit.
            _ => Self {
                min: bytes.saturating_sub(unit / 2),
                max: bytes.saturating_add(unit.saturating_sub(1) / 2),
            },
        })
    }
}

/// A size word's range, the same limits as [`SizeGroup::of`].
fn group_range(word: &str) -> Option<SizeRange> {
    let group = match word {
        "empty" => SizeGroup::Empty,
        "tiny" => SizeGroup::Tiny,
        "small" => SizeGroup::Small,
        "medium" => SizeGroup::Medium,
        "large" => SizeGroup::Large,
        "huge" => SizeGroup::Huge,
        "gigantic" => SizeGroup::Gigantic,
        _ => return None,
    };
    // Each group's first byte count, found from the group limits so the two can't disagree.
    let starts = [0, 1, 16_384, MB + 1, 128 * MB + 1, GB + 1, 4 * GB + 1];
    let index = starts.iter().position(|&b| SizeGroup::of(b) == group)?;
    let min = starts[index];
    let max = starts.get(index + 1).map_or(u64::MAX, |next| next - 1);
    Some(SizeRange { min, max })
}

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;
const TB: u64 = 1024 * GB;

/// A size like `10mb` or `1.5g`: its bytes, and the bytes in its unit.
fn amount(text: &str) -> Option<(u64, u64)> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let unit = match unit.trim() {
        "" | "b" => 1,
        "k" | "kb" => KB,
        "m" | "mb" => MB,
        "g" | "gb" => GB,
        "t" | "tb" => TB,
        _ => return None,
    };
    if number.is_empty() || number.starts_with('.') || number.ends_with('.') {
        return None;
    }
    let value: f64 = number.parse().ok()?;
    let bytes = value * unit as f64;
    if !bytes.is_finite() || bytes < 0.0 || bytes > u64::MAX as f64 {
        return None;
    }
    // Rounded to whole bytes; the range above is checked, so the conversion can't wrap.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((bytes.round() as u64, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(text: &str) -> (u64, u64) {
        let r = SizeRange::parse(text).unwrap_or(SizeRange { min: 1, max: 0 });
        (r.min, r.max)
    }

    #[test]
    fn comparisons() {
        assert_eq!(range(">10mb"), (10 * MB + 1, u64::MAX));
        assert_eq!(range(">=10mb"), (10 * MB, u64::MAX));
        assert_eq!(range("<1kb"), (0, KB - 1));
        assert_eq!(range("<=1kb"), (0, KB));
        assert_eq!(range(">0"), (1, u64::MAX));
        assert!(SizeRange::parse("<0").is_none());
    }

    #[test]
    fn units_and_decimals() {
        assert_eq!(range(">1.5gb"), (GB + GB / 2 + 1, u64::MAX));
        assert_eq!(range(">2k"), (2 * KB + 1, u64::MAX));
        assert_eq!(range(">2 KB"), (2 * KB + 1, u64::MAX));
        assert_eq!(range(">1TB"), (TB + 1, u64::MAX));
        assert_eq!(range(">100"), (101, u64::MAX));
    }

    #[test]
    fn a_bare_size_is_what_shows_as_that_size() {
        let r = SizeRange::parse("3mb").unwrap_or(SizeRange { min: 1, max: 0 });
        assert!(r.accepts(3 * MB));
        assert!(r.accepts(3 * MB + 400 * KB));
        assert!(!r.accepts(3 * MB + 600 * KB));
        assert!(r.accepts(3 * MB - 500 * KB));
        assert_eq!(range("=0"), (0, 0));
        assert_eq!(range("512"), (512, 512));
    }

    #[test]
    fn ranges() {
        let r = SizeRange::parse("1mb..10mb").unwrap_or(SizeRange { min: 1, max: 0 });
        assert!(r.accepts(MB) && r.accepts(10 * MB) && r.accepts(5 * MB));
        assert!(!r.accepts(MB - 1) && !r.accepts(11 * MB));
        assert_eq!(range("..1kb"), (0, KB + 512));
        assert_eq!(range("1kb.."), (KB, u64::MAX));
        assert!(SizeRange::parse("10mb..1mb").is_none());
    }

    #[test]
    fn words_match_the_size_groups() {
        for (word, inside, outside) in [
            ("empty", 0, 1),
            ("tiny", 16_383, 16_384),
            ("small", MB, MB + 1),
            ("medium", 128 * MB, 128 * MB + 1),
            ("large", GB, GB + 1),
            ("huge", 4 * GB, 4 * GB + 1),
            ("gigantic", 5 * GB, 0),
        ] {
            let r = SizeRange::parse(word).unwrap_or(SizeRange { min: 1, max: 0 });
            assert!(r.accepts(inside), "{word} should take {inside}");
            assert!(!r.accepts(outside), "{word} shouldn't take {outside}");
        }
        assert!(SizeRange::parse("Tiny").is_some());
    }

    #[test]
    fn nonsense_is_not_understood() {
        for text in [
            "", "big", ">", ">mb", "1.2.3mb", "10xb", ".5mb", "5.mb", "-1", "..", "1e9",
        ] {
            assert!(SizeRange::parse(text).is_none(), "{text:?}");
        }
    }
}
