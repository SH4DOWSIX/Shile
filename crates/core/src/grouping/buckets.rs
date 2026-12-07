//! The groups an item can fall into when the list is grouped by date or by size, with their
//! names and their natural order (newest first; smallest first).
//!
//! Dates are compared as calendar days in the user's local time (the caller converts, so this
//! stays free of Windows calls). Weeks start on Monday.

use crate::format::LocalTime;

/// A date group, newest first in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DateGroup {
    /// After today (a wrong clock, or a camera's).
    Future,
    Today,
    Yesterday,
    EarlierThisWeek,
    LastWeek,
    EarlierThisMonth,
    LastMonth,
    EarlierThisYear,
    /// An earlier year, named by its number. Later years come first.
    Year(std::cmp::Reverse<i32>),
    /// No date reported.
    Unknown,
}

impl DateGroup {
    /// The group for a moment `when` (local time), seen from `now` (local time).
    pub fn of(when: Option<LocalTime>, now: LocalTime) -> Self {
        let Some(when) = when else {
            return Self::Unknown;
        };
        let (day, today) = (when.day_number(), now.day_number());
        // Monday of this week (1970-01-01 was a Thursday).
        let monday = today - (today + 3).rem_euclid(7);
        let (last_month_year, last_month) = if now.month == 1 {
            (now.year - 1, 12)
        } else {
            (now.year, now.month - 1)
        };
        match today - day {
            ..0 => Self::Future,
            0 => Self::Today,
            1 => Self::Yesterday,
            _ if day >= monday => Self::EarlierThisWeek,
            _ if day >= monday - 7 => Self::LastWeek,
            _ if when.year == now.year && when.month == now.month => Self::EarlierThisMonth,
            _ if when.year == last_month_year && when.month == last_month => Self::LastMonth,
            _ if when.year == now.year => Self::EarlierThisYear,
            _ => Self::Year(std::cmp::Reverse(when.year)),
        }
    }

    /// Its heading.
    pub fn label(self) -> String {
        match self {
            Self::Future => "Later than today".to_owned(),
            Self::Today => "Today".to_owned(),
            Self::Yesterday => "Yesterday".to_owned(),
            Self::EarlierThisWeek => "Earlier this week".to_owned(),
            Self::LastWeek => "Last week".to_owned(),
            Self::EarlierThisMonth => "Earlier this month".to_owned(),
            Self::LastMonth => "Last month".to_owned(),
            Self::EarlierThisYear => "Earlier this year".to_owned(),
            Self::Year(year) => year.0.to_string(),
            Self::Unknown => "No date".to_owned(),
        }
    }
}

/// A size group for files (folders get a group of their own), smallest first in this order.
/// The limits are Explorer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SizeGroup {
    Empty,
    Tiny,
    Small,
    Medium,
    Large,
    Huge,
    Gigantic,
}

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

impl SizeGroup {
    /// The group for a file of `bytes`.
    pub fn of(bytes: u64) -> Self {
        match bytes {
            0 => Self::Empty,
            1..=16_383 => Self::Tiny,
            b if b <= MB => Self::Small,
            b if b <= 128 * MB => Self::Medium,
            b if b <= GB => Self::Large,
            b if b <= 4 * GB => Self::Huge,
            _ => Self::Gigantic,
        }
    }

    /// Its heading, with the sizes it covers.
    pub fn label(self) -> &'static str {
        match self {
            Self::Empty => "Empty",
            Self::Tiny => "Tiny (under 16 KB)",
            Self::Small => "Small (16 KB to 1 MB)",
            Self::Medium => "Medium (1 to 128 MB)",
            Self::Large => "Large (128 MB to 1 GB)",
            Self::Huge => "Huge (1 to 4 GB)",
            Self::Gigantic => "Gigantic (over 4 GB)",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u8, day: u8) -> LocalTime {
        LocalTime {
            year,
            month,
            day,
            hour: 12,
            minute: 0,
        }
    }

    #[test]
    fn dates_fall_into_the_nearest_group() {
        // Saturday 5 December 2026; this week began on Monday 30 November.
        let now = day(2026, 12, 5);
        let group = |when| DateGroup::of(Some(when), now);
        assert_eq!(group(day(2026, 12, 6)), DateGroup::Future);
        assert_eq!(group(day(2026, 12, 5)), DateGroup::Today);
        assert_eq!(group(day(2026, 12, 4)), DateGroup::Yesterday);
        assert_eq!(group(day(2026, 11, 30)), DateGroup::EarlierThisWeek);
        assert_eq!(group(day(2026, 11, 29)), DateGroup::LastWeek);
        assert_eq!(group(day(2026, 11, 23)), DateGroup::LastWeek);
        // Last month, before last week.
        assert_eq!(group(day(2026, 11, 22)), DateGroup::LastMonth);
        assert_eq!(group(day(2026, 10, 31)), DateGroup::EarlierThisYear);
        assert_eq!(group(day(2026, 1, 1)), DateGroup::EarlierThisYear);
        assert_eq!(
            group(day(2025, 12, 31)),
            DateGroup::Year(std::cmp::Reverse(2025))
        );
        assert_eq!(DateGroup::of(None, now), DateGroup::Unknown);
    }

    #[test]
    fn earlier_this_month_and_last_month_across_the_new_year() {
        // Thursday 21 January 2027; the week began on Monday 18 January.
        let now = day(2027, 1, 21);
        let group = |when| DateGroup::of(Some(when), now);
        assert_eq!(group(day(2027, 1, 18)), DateGroup::EarlierThisWeek);
        assert_eq!(group(day(2027, 1, 11)), DateGroup::LastWeek);
        assert_eq!(group(day(2027, 1, 10)), DateGroup::EarlierThisMonth);
        assert_eq!(group(day(2026, 12, 1)), DateGroup::LastMonth);
        assert_eq!(
            group(day(2026, 11, 30)),
            DateGroup::Year(std::cmp::Reverse(2026))
        );
    }

    #[test]
    fn date_groups_run_newest_first() {
        let mut groups = vec![
            DateGroup::Unknown,
            DateGroup::Year(std::cmp::Reverse(2020)),
            DateGroup::Today,
            DateGroup::Year(std::cmp::Reverse(2024)),
            DateGroup::Future,
        ];
        groups.sort();
        let labels: Vec<String> = groups.into_iter().map(DateGroup::label).collect();
        assert_eq!(
            labels,
            ["Later than today", "Today", "2024", "2020", "No date"]
        );
    }

    #[test]
    fn sizes_use_explorers_limits() {
        assert_eq!(SizeGroup::of(0), SizeGroup::Empty);
        assert_eq!(SizeGroup::of(1), SizeGroup::Tiny);
        assert_eq!(SizeGroup::of(16 * KB - 1), SizeGroup::Tiny);
        assert_eq!(SizeGroup::of(16 * KB), SizeGroup::Small);
        assert_eq!(SizeGroup::of(MB), SizeGroup::Small);
        assert_eq!(SizeGroup::of(MB + 1), SizeGroup::Medium);
        assert_eq!(SizeGroup::of(128 * MB + 1), SizeGroup::Large);
        assert_eq!(SizeGroup::of(GB + 1), SizeGroup::Huge);
        assert_eq!(SizeGroup::of(4 * GB + 1), SizeGroup::Gigantic);
    }
}
