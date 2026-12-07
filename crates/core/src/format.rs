//! Turning raw values into the text the UI shows (sizes, counts, dates).

/// A file size the way people read it: `512 bytes`, `4.2 KB`, `17 MB`, `1.3 GB`.
/// One decimal below 10 units, none above, using 1024-based units as Explorer does.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return if bytes == 1 {
            "1 byte".into()
        } else {
            format!("{bytes} bytes")
        };
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let name = UNITS.get(unit).copied().unwrap_or("PB");
    if value < 10.0 {
        format!("{value:.1} {name}")
    } else {
        format!("{value:.0} {name}")
    }
}

/// A size with its exact byte count after it, for details: `4.2 KB (4,300 bytes)`. Below 1 KB
/// the short form is already exact, so it's given alone.
pub fn size_exact(bytes: u64) -> String {
    if bytes < 1024 {
        return size(bytes);
    }
    let exact = usize::try_from(bytes).map_or_else(|_| bytes.to_string(), count);
    format!("{} ({exact} bytes)", size(bytes))
}

/// A count with thousands separators: `100000` → `100,000`.
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A path shortened to at most `max` characters by leaving out folders in the middle, keeping
/// the drive and the last folders: `C:\…\opsbox\dest`. A last name too long even on its own
/// keeps its end: `…name indeed`.
pub fn short_path(path: &str, max: usize) -> String {
    if path.chars().count() <= max {
        return path.to_owned();
    }
    let parts: Vec<&str> = path.split('\\').filter(|p| !p.is_empty()).collect();
    // A network place keeps its server and share together.
    let (first, rest) = if path.starts_with(r"\\") && parts.len() >= 2 {
        (format!(r"\\{}\{}", parts[0], parts[1]), &parts[2..])
    } else {
        (
            parts.first().copied().unwrap_or_default().to_owned(),
            parts.get(1..).unwrap_or_default(),
        )
    };
    // "first\…" then each part kept with its separator.
    let mut len = first.chars().count() + 2;
    let mut tail: Vec<&str> = Vec::new();
    for part in rest.iter().rev() {
        let more = part.chars().count() + 1;
        if len + more > max {
            break;
        }
        len += more;
        tail.push(part);
    }
    if !tail.is_empty() {
        tail.reverse();
        return format!("{first}\\\u{2026}\\{}", tail.join("\\"));
    }
    let name = rest.last().or(parts.last()).copied().unwrap_or(path);
    let chars: Vec<char> = name.chars().collect();
    let keep: String = chars[chars.len().saturating_sub(max.saturating_sub(1))..]
        .iter()
        .collect();
    format!("\u{2026}{keep}")
}

/// A moment in the user's local time, as the platform layer reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    /// Year, like 2026.
    pub year: i32,
    /// Month, 1-12.
    pub month: u8,
    /// Day of the month, 1-31.
    pub day: u8,
    /// Hour, 0-23.
    pub hour: u8,
    /// Minute, 0-59.
    pub minute: u8,
}

impl LocalTime {
    /// Days since 1970-01-01 for this date (negative before), for comparing calendar days.
    pub(crate) fn day_number(self) -> i64 {
        // Howard Hinnant's days-from-civil algorithm.
        let (m, d) = (i64::from(self.month), i64::from(self.day));
        let y = i64::from(self.year) - i64::from(m <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// When something was last modified, the friendly way: "Just now", "5 min ago", "3 h ago",
/// "Today, 14:32", "Yesterday, 09:10", "12 Mar, 14:32", then "12 Mar 2023" for other years.
/// `seconds_ago` is how long ago it was; a negative value (a date in the future, from a wrong
/// clock) always shows the full date.
pub fn modified(when: LocalTime, now: LocalTime, seconds_ago: i64) -> String {
    let time = format!("{:02}:{:02}", when.hour, when.minute);
    let days_ago = now.day_number() - when.day_number();
    let month = MONTHS
        .get(usize::from(when.month.saturating_sub(1)))
        .copied()
        .unwrap_or("?");
    match seconds_ago {
        0..60 if days_ago == 0 => "Just now".to_owned(),
        60..3600 if days_ago == 0 => format!("{} min ago", seconds_ago / 60),
        3600..21600 if days_ago == 0 => format!("{} h ago", seconds_ago / 3600),
        0.. if days_ago == 0 => format!("Today, {time}"),
        0.. if days_ago == 1 => format!("Yesterday, {time}"),
        0.. if when.year == now.year => format!("{} {month}, {time}", when.day),
        _ => format!("{} {month} {}", when.day, when.year),
    }
}

/// A date and time in full, for details: "12 Mar 2026, 14:32".
pub fn full_date(when: LocalTime) -> String {
    let month = MONTHS
        .get(usize::from(when.month.saturating_sub(1)))
        .copied()
        .unwrap_or("?");
    format!(
        "{} {month} {}, {:02}:{:02}",
        when.day, when.year, when.hour, when.minute
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_lose_their_middle_folders() {
        let long = r"C:\Users\Someone\AppData\Local\Temp\claude\scratchpad\opsbox\dest";
        assert_eq!(short_path(r"E:\Backup", 30), r"E:\Backup");
        assert_eq!(
            short_path(long, 30),
            "C:\\\u{2026}\\scratchpad\\opsbox\\dest"
        );
        assert!(short_path(long, 30).chars().count() <= 30);
        assert_eq!(
            short_path(r"\\nas\photos\2024\summer\beach\day one", 26),
            "\\\\nas\\photos\\\u{2026}\\day one"
        );
        assert_eq!(
            short_path(r"C:\a very long folder name indeed", 12),
            "\u{2026}name indeed"
        );
        // A long share name alone: its end is kept.
        assert_eq!(
            short_path(r"\\server\a very long share name", 10),
            "\u{2026}hare name"
        );
    }

    fn at(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> LocalTime {
        LocalTime {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    #[test]
    fn recent_times_are_relative() {
        let now = at(2026, 12, 2, 15, 0);
        assert_eq!(modified(at(2026, 12, 2, 14, 59), now, 30), "Just now");
        assert_eq!(modified(at(2026, 12, 2, 14, 55), now, 300), "5 min ago");
        assert_eq!(modified(at(2026, 12, 2, 12, 0), now, 3 * 3600), "3 h ago");
        assert_eq!(
            modified(at(2026, 12, 2, 8, 5), now, 7 * 3600),
            "Today, 08:05"
        );
    }

    #[test]
    fn older_times_show_the_date() {
        let now = at(2026, 12, 2, 9, 0);
        assert_eq!(
            modified(at(2026, 12, 1, 23, 30), now, 9 * 3600),
            "Yesterday, 23:30"
        );
        assert_eq!(modified(at(2026, 3, 12, 14, 32), now, 1), "12 Mar, 14:32");
        assert_eq!(modified(at(2023, 3, 12, 14, 32), now, 1), "12 Mar 2023");
        // Yesterday across a month and a year boundary.
        let new_year = at(2027, 1, 1, 0, 30);
        assert_eq!(
            modified(at(2026, 12, 31, 22, 0), new_year, 9000),
            "Yesterday, 22:00"
        );
    }

    #[test]
    fn a_short_time_ago_but_before_midnight_is_yesterday() {
        let now = at(2026, 12, 2, 0, 10);
        assert_eq!(
            modified(at(2026, 12, 1, 23, 55), now, 900),
            "Yesterday, 23:55"
        );
    }

    #[test]
    fn future_dates_show_in_full() {
        let now = at(2026, 12, 2, 9, 0);
        assert_eq!(modified(at(2030, 1, 5, 9, 0), now, -100), "5 Jan 2030");
    }

    #[test]
    fn day_numbers_match_the_calendar() {
        assert_eq!(at(1970, 1, 1, 0, 0).day_number(), 0);
        assert_eq!(
            at(2000, 3, 1, 0, 0).day_number() - at(2000, 2, 28, 0, 0).day_number(),
            2
        );
        assert_eq!(at(1969, 12, 31, 0, 0).day_number(), -1);
    }

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(1023), "1023 bytes");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(4_300), "4.2 KB");
        assert_eq!(size(17 * 1024 * 1024), "17 MB");
        assert_eq!(size(u64::MAX), "16384 PB");
    }

    #[test]
    fn exact_sizes() {
        assert_eq!(size_exact(0), "0 bytes");
        assert_eq!(size_exact(1023), "1023 bytes");
        assert_eq!(size_exact(4_300), "4.2 KB (4,300 bytes)");
        assert_eq!(size_exact(17 * 1024 * 1024), "17 MB (17,825,792 bytes)");
    }

    #[test]
    fn full_dates() {
        assert_eq!(full_date(at(2026, 3, 12, 14, 32)), "12 Mar 2026, 14:32");
        assert_eq!(full_date(at(2023, 12, 1, 9, 5)), "1 Dec 2023, 09:05");
    }

    #[test]
    fn counts() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1,000");
        assert_eq!(count(100_000), "100,000");
        assert_eq!(count(1_234_567), "1,234,567");
    }
}
