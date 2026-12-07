//! `dm:` in search text: which modified dates a search accepts.
//!
//! Forms (all in the user's local time; weeks start on Monday, as the date groups do):
//! - `today`, `yesterday`; `thisweek`, `lastweek`, `thismonth`, `lastmonth`, `thisyear`,
//!   `lastyear` (calendar periods);
//! - `7d`, `2w`, `3m`, `1y`: the last 7 days (or weeks, months, years), counted back from this
//!   minute, so `dm:1d` is the last 24 hours;
//! - a year `2026`, a month `2026-11` or a day `2026-11-05` (`/` or `.` may stand for `-`);
//! - those dates after `>`, `>=`, `<`, `<=` or `=`, or as a range `2026-01..2026-03` (an end may
//!   be left out); a range takes in the whole of both ends.
//!
//! An item with no date never matches a `dm:` filter. Everything is worked out in minutes from
//! [`LocalTime`]s the caller gives (no clock is read here).

use crate::format::LocalTime;

/// A `dm:` filter as written; [`DateSpec::window`] turns it into minutes for a given "now".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateSpec {
    Today,
    Yesterday,
    /// The current week, month or year.
    This(Period),
    /// The one before it.
    Previous(Period),
    /// The last `count` days, weeks, months or years up to now.
    Last {
        count: u32,
        span: Span,
    },
    /// From the first minute of `from` to the last of `to`; `None` leaves that end open.
    Between {
        from: Option<Moment>,
        to: Option<Moment>,
    },
}

/// A calendar period for `thisweek` and the like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Year,
}

/// The unit of `7d`, `2w`, `3m`, `1y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Days,
    Weeks,
    Months,
    Years,
}

/// One end of an absolute range: a minute (see [`minute_of`]).
pub type Moment = i64;

/// The minutes a filter accepts: `from` to `to`, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub from: i64,
    pub to: i64,
}

impl Window {
    /// Whether a moment `when` is inside (`None`, no date, never is).
    pub fn accepts(self, when: Option<LocalTime>) -> bool {
        when.is_some_and(|w| (self.from..=self.to).contains(&minute_of(w)))
    }
}

const DAY: i64 = 24 * 60;

/// Minutes since 1970-01-01 00:00 for a local time.
pub fn minute_of(t: LocalTime) -> i64 {
    t.day_number() * DAY + i64::from(t.hour) * 60 + i64::from(t.minute)
}

/// Midnight starting a calendar day.
fn first_minute(year: i32, month: u8, day: u8) -> i64 {
    date(year, month, day).day_number() * DAY
}

fn date(year: i32, month: u8, day: u8) -> LocalTime {
    LocalTime {
        year,
        month,
        day,
        hour: 0,
        minute: 0,
    }
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// The month `back` months before `year`/`month`.
fn months_back(year: i32, month: u8, back: i64) -> Option<(i32, u8)> {
    let index = i64::from(year) * 12 + i64::from(month) - 1 - back;
    let year = i32::try_from(index.div_euclid(12)).ok()?;
    let month = u8::try_from(index.rem_euclid(12) + 1).ok()?;
    Some((year, month))
}

impl DateSpec {
    /// The filter written after `dm:`, or `None` when it isn't understood.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase();
        let word = match text.as_str() {
            "today" => Some(Self::Today),
            "yesterday" => Some(Self::Yesterday),
            "thisweek" => Some(Self::This(Period::Week)),
            "thismonth" => Some(Self::This(Period::Month)),
            "thisyear" => Some(Self::This(Period::Year)),
            "lastweek" => Some(Self::Previous(Period::Week)),
            "lastmonth" => Some(Self::Previous(Period::Month)),
            "lastyear" => Some(Self::Previous(Period::Year)),
            _ => None,
        };
        if word.is_some() {
            return word;
        }
        if let Some(last) = last(&text) {
            return Some(last);
        }
        if let Some((low, high)) = text.split_once("..") {
            if low.is_empty() && high.is_empty() {
                return None;
            }
            let from = if low.is_empty() {
                None
            } else {
                Some(calendar(low)?.0)
            };
            let to = if high.is_empty() {
                None
            } else {
                Some(calendar(high)?.1)
            };
            if let (Some(f), Some(t)) = (from, to)
                && f > t
            {
                return None;
            }
            return Some(Self::Between { from, to });
        }
        let (op, rest) = ["<=", ">=", "<", ">", "="]
            .iter()
            .find_map(|op| text.strip_prefix(op).map(|rest| (*op, rest)))
            .unwrap_or(("", text.as_str()));
        let (first, last) = calendar(rest)?;
        let (from, to) = match op {
            ">" => (Some(last + 1), None),
            ">=" => (Some(first), None),
            "<" => (None, Some(first - 1)),
            "<=" => (None, Some(last)),
            _ => (Some(first), Some(last)),
        };
        Some(Self::Between { from, to })
    }

    /// The minutes accepted, seen from `now`.
    pub fn window(self, now: LocalTime) -> Window {
        let now_minute = minute_of(now);
        let today = first_minute(now.year, now.month, now.day);
        let open = |from: i64, to: i64| Window { from, to };
        match self {
            Self::Today => open(today, today + DAY - 1),
            Self::Yesterday => open(today - DAY, today - 1),
            Self::This(period) | Self::Previous(period) => {
                let previous = matches!(self, Self::Previous(_));
                let (from, next) = match period {
                    Period::Week => {
                        let day = now.day_number();
                        let monday = (day - (day + 3).rem_euclid(7)) * DAY;
                        if previous {
                            (monday - 7 * DAY, monday)
                        } else {
                            (monday, monday + 7 * DAY)
                        }
                    }
                    Period::Month => {
                        let back = i64::from(previous);
                        let start = months_back(now.year, now.month, back)
                            .map_or(i64::MIN, |(y, m)| first_minute(y, m, 1));
                        let end = months_back(now.year, now.month, back - 1)
                            .map_or(i64::MAX, |(y, m)| first_minute(y, m, 1));
                        (start, end)
                    }
                    Period::Year => {
                        let year = now.year - i32::from(previous);
                        (first_minute(year, 1, 1), first_minute(year + 1, 1, 1))
                    }
                };
                open(from, next.saturating_sub(1))
            }
            Self::Last { count, span } => {
                let count = i64::from(count);
                let from = match span {
                    Span::Days => now_minute - count * DAY,
                    Span::Weeks => now_minute - count * 7 * DAY,
                    Span::Months | Span::Years => {
                        let back = if span == Span::Years {
                            count * 12
                        } else {
                            count
                        };
                        match months_back(now.year, now.month, back) {
                            Some((y, m)) => {
                                let day = now.day.min(days_in_month(y, m));
                                minute_of(LocalTime {
                                    year: y,
                                    month: m,
                                    day,
                                    ..now
                                })
                            }
                            None => i64::MIN,
                        }
                    }
                };
                open(from, now_minute)
            }
            Self::Between { from, to } => open(from.unwrap_or(i64::MIN), to.unwrap_or(i64::MAX)),
        }
    }
}

/// `7d`, `2w`, `3m`, `1y`.
fn last(text: &str) -> Option<DateSpec> {
    let unit = text.chars().last()?;
    let span = match unit {
        'd' => Span::Days,
        'w' => Span::Weeks,
        'm' => Span::Months,
        'y' => Span::Years,
        _ => return None,
    };
    let number = &text[..text.len() - 1];
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let count: u32 = number.parse().ok()?;
    (count > 0 && count <= 10_000).then_some(DateSpec::Last { count, span })
}

/// A year, month or day: its first and last minute.
fn calendar(text: &str) -> Option<(i64, i64)> {
    let parts: Vec<&str> = text.split(['-', '/', '.']).collect();
    let number = |s: &str, len: std::ops::RangeInclusive<usize>| -> Option<u32> {
        (len.contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let year = i32::try_from(number(parts.first()?, 4..=4)?).ok()?;
    match parts.len() {
        1 => Some((first_minute(year, 1, 1), first_minute(year + 1, 1, 1) - 1)),
        2 | 3 => {
            let month = u8::try_from(number(parts[1], 1..=2)?).ok()?;
            if !(1..=12).contains(&month) {
                return None;
            }
            if parts.len() == 2 {
                let (ny, nm) = months_back(year, month, -1)?;
                return Some((first_minute(year, month, 1), first_minute(ny, nm, 1) - 1));
            }
            let day = u8::try_from(number(parts[2], 1..=2)?).ok()?;
            if day == 0 || day > days_in_month(year, month) {
                return None;
            }
            let start = first_minute(year, month, day);
            Some((start, start + DAY - 1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> LocalTime {
        LocalTime {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    /// Sunday 6 December 2026, 15:30.
    fn now() -> LocalTime {
        at(2026, 12, 6, 15, 30)
    }

    fn takes(spec: &str, when: LocalTime) -> bool {
        DateSpec::parse(spec).is_some_and(|s| s.window(now()).accepts(Some(when)))
    }

    #[test]
    fn today_and_yesterday() {
        assert!(takes("today", at(2026, 12, 6, 0, 0)));
        assert!(takes("Today", at(2026, 12, 6, 23, 59)));
        assert!(!takes("today", at(2026, 12, 5, 23, 59)));
        assert!(takes("yesterday", at(2026, 12, 5, 8, 0)));
        assert!(!takes("yesterday", at(2026, 12, 6, 8, 0)));
    }

    #[test]
    fn calendar_periods() {
        // The week of Sunday 6 December started on Monday 30 November.
        assert!(takes("thisweek", at(2026, 11, 30, 0, 0)));
        assert!(!takes("thisweek", at(2026, 11, 29, 23, 59)));
        assert!(takes("lastweek", at(2026, 11, 23, 0, 0)));
        assert!(takes("lastweek", at(2026, 11, 29, 23, 59)));
        assert!(!takes("lastweek", at(2026, 11, 30, 0, 0)));
        assert!(takes("thismonth", at(2026, 12, 1, 0, 0)));
        assert!(!takes("thismonth", at(2026, 11, 30, 23, 59)));
        assert!(takes("lastmonth", at(2026, 11, 1, 0, 0)));
        assert!(!takes("lastmonth", at(2026, 10, 31, 23, 59)));
        assert!(takes("thisyear", at(2026, 1, 1, 0, 0)));
        assert!(takes("lastyear", at(2025, 12, 31, 23, 59)));
        assert!(!takes("lastyear", at(2026, 1, 1, 0, 0)));
    }

    #[test]
    fn last_month_in_january_is_december() {
        let jan = at(2027, 1, 10, 12, 0);
        let w = DateSpec::Previous(Period::Month).window(jan);
        assert!(w.accepts(Some(at(2026, 12, 31, 23, 59))));
        assert!(!w.accepts(Some(at(2027, 1, 1, 0, 0))));
    }

    #[test]
    fn counted_back_from_now() {
        assert!(takes("1d", at(2026, 12, 5, 15, 30)));
        assert!(!takes("1d", at(2026, 12, 5, 15, 29)));
        assert!(takes("7d", at(2026, 11, 29, 16, 0)));
        assert!(!takes("7d", at(2026, 11, 29, 15, 0)));
        assert!(takes("2w", at(2026, 11, 22, 15, 30)));
        assert!(takes("3m", at(2026, 9, 6, 15, 30)));
        assert!(!takes("3m", at(2026, 9, 6, 15, 29)));
        assert!(takes("1y", at(2025, 12, 6, 15, 30)));
        // Not later than now.
        assert!(!takes("7d", at(2026, 12, 6, 15, 31)));
    }

    #[test]
    fn months_back_from_the_31st_land_on_the_months_last_day() {
        let w = DateSpec::parse("1m")
            .map(|s| s.window(at(2026, 3, 31, 10, 0)))
            .unwrap_or(Window { from: 1, to: 0 });
        assert!(w.accepts(Some(at(2026, 2, 28, 10, 0))));
        assert!(!w.accepts(Some(at(2026, 2, 28, 9, 59))));
    }

    #[test]
    fn years_months_and_days() {
        assert!(takes("2026", at(2026, 1, 1, 0, 0)));
        assert!(takes("2026", at(2026, 12, 31, 23, 59)));
        assert!(!takes("2026", at(2025, 12, 31, 23, 59)));
        assert!(takes("2026-11", at(2026, 11, 30, 23, 59)));
        assert!(!takes("2026-11", at(2026, 12, 1, 0, 0)));
        assert!(takes("2026-2", at(2026, 2, 14, 0, 0)));
        assert!(takes("2026-11-05", at(2026, 11, 5, 12, 0)));
        assert!(takes("2026/11/5", at(2026, 11, 5, 12, 0)));
        assert!(takes("2026.11.05", at(2026, 11, 5, 0, 0)));
        assert!(!takes("2026-11-05", at(2026, 11, 6, 0, 0)));
        assert!(takes("2024-02-29", at(2024, 2, 29, 9, 0)));
        assert!(takes("2026-12", at(2026, 12, 31, 23, 59)));
    }

    #[test]
    fn comparisons_and_ranges() {
        assert!(takes(">2026-11", at(2026, 12, 1, 0, 0)));
        assert!(!takes(">2026-11", at(2026, 11, 30, 23, 59)));
        assert!(takes(">=2026-11", at(2026, 11, 1, 0, 0)));
        assert!(takes("<2026", at(2025, 12, 31, 23, 59)));
        assert!(!takes("<2026", at(2026, 1, 1, 0, 0)));
        assert!(takes("<=2026-01-15", at(2026, 1, 15, 23, 59)));
        assert!(takes("=2026-01-15", at(2026, 1, 15, 1, 0)));
        assert!(takes("2026-01..2026-03", at(2026, 3, 31, 23, 59)));
        assert!(takes("2026-01..2026-03", at(2026, 1, 1, 0, 0)));
        assert!(!takes("2026-01..2026-03", at(2026, 4, 1, 0, 0)));
        assert!(takes("..2025", at(1999, 1, 1, 0, 0)));
        assert!(takes("2026-12..", at(2030, 1, 1, 0, 0)));
    }

    #[test]
    fn no_date_never_matches() {
        let w = DateSpec::Between {
            from: None,
            to: None,
        }
        .window(now());
        assert!(!w.accepts(None));
    }

    #[test]
    fn nonsense_is_not_understood() {
        for text in [
            "",
            "soon",
            "0d",
            "7x",
            "d",
            "-3d",
            "26-11",
            "2026-13",
            "2026-02-30",
            "2026-1-1-1",
            "2026-03..2026-01",
            "..",
            ">",
            "20261",
            "2026-",
        ] {
            assert!(DateSpec::parse(text).is_none(), "{text:?}");
        }
    }
}
