//! Tests for grouping a listing by type, date or size, and folding groups.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::*;
use crate::entry::Entry;
use crate::format::LocalTime;

/// Types are named by extension; a moment's "local time" is its day count from the epoch,
/// laid out as days in January 2026 onwards (good enough to place items in date groups).
fn namer_at(
    now_day: u8,
) -> (
    impl Fn(&Entry) -> String,
    impl Fn(SystemTime) -> Option<LocalTime>,
    LocalTime,
) {
    let type_label = |e: &Entry| {
        if e.opens_as_folder() {
            "File folder".to_owned()
        } else {
            format!("{} File", e.extension().to_uppercase())
        }
    };
    let local = |t: SystemTime| {
        let days = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() / 86_400;
        Some(LocalTime {
            year: 2026,
            month: 1,
            day: u8::try_from(days).ok()?,
            hour: 12,
            minute: 0,
        })
    };
    let now = LocalTime {
        year: 2026,
        month: 1,
        day: now_day,
        hour: 12,
        minute: 0,
    };
    (type_label, local, now)
}

fn on_day(mut entry: Entry, day: u64) -> Entry {
    entry.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(day * 86_400 + 3600));
    entry
}

fn names(rows: &[Entry]) -> Vec<&str> {
    rows.iter().map(|e| e.name.as_str()).collect()
}

fn labels(arrangement: &Arrangement) -> Vec<(&str, usize)> {
    arrangement
        .groups()
        .iter()
        .map(|g| (g.label.as_str(), g.total))
        .collect()
}

fn group(
    rows: Vec<Entry>,
    by: GroupBy,
    reverse: bool,
    collapsed: &[&str],
) -> (Arc<[Entry]>, Arrangement) {
    // Thursday 15 January 2026; the week began on Monday 12 January.
    let (type_label, local, now) = namer_at(15);
    let namer = Namer {
        type_label: &type_label,
        local_time: &local,
        now: Some(now),
    };
    let collapsed: HashSet<String> = collapsed.iter().map(|s| (*s).to_owned()).collect();
    arrange(rows.into(), by, reverse, &collapsed, &namer)
}

fn sample() -> Vec<Entry> {
    vec![
        Entry::dir("Photos"),
        Entry::file("b.txt", 100),
        Entry::file("a.jpg", 2_000_000),
        Entry::file("c.txt", 0),
        Entry::dir("Music"),
    ]
}

#[test]
fn ungrouped_rows_come_back_untouched() {
    let rows: Arc<[Entry]> = sample().into();
    let (type_label, local, now) = namer_at(15);
    let namer = Namer {
        type_label: &type_label,
        local_time: &local,
        now: Some(now),
    };
    let (out, arrangement) = arrange(rows.clone(), GroupBy::None, false, &HashSet::new(), &namer);
    assert!(Arc::ptr_eq(&rows, &out));
    assert!(!arrangement.is_grouped());
    assert_eq!(arrangement.line_count(), 5);
    assert_eq!(arrangement.line(4), Line::Item(4));
    assert_eq!(arrangement.line(5), Line::Past);
    assert_eq!(arrangement.line_of_item(3), 3);
}

#[test]
fn by_type_folders_first_then_a_to_z_keeping_the_sort_order() {
    let (rows, arrangement) = group(sample(), GroupBy::Type, false, &[]);
    assert_eq!(
        labels(&arrangement),
        [("File folder", 2), ("JPG File", 1), ("TXT File", 2)]
    );
    assert_eq!(names(&rows), ["Photos", "Music", "a.jpg", "b.txt", "c.txt"]);
    // Turned round, folders still come first.
    let (_, arrangement) = group(sample(), GroupBy::Type, true, &[]);
    assert_eq!(
        labels(&arrangement),
        [("File folder", 2), ("TXT File", 2), ("JPG File", 1)]
    );
}

#[test]
fn by_size_folders_apart_then_smallest_first() {
    let (rows, arrangement) = group(sample(), GroupBy::Size, false, &[]);
    assert_eq!(
        labels(&arrangement),
        [
            ("Folders", 2),
            ("Empty", 1),
            ("Tiny (under 16 KB)", 1),
            ("Medium (1 to 128 MB)", 1)
        ]
    );
    assert_eq!(names(&rows), ["Photos", "Music", "c.txt", "b.txt", "a.jpg"]);
}

#[test]
fn by_date_newest_first_and_turned_round() {
    let rows = vec![
        on_day(Entry::file("old.txt", 1), 2),
        on_day(Entry::file("today.txt", 1), 15),
        Entry::file("undated.txt", 1),
        on_day(Entry::file("monday.txt", 1), 12),
        on_day(Entry::file("yesterday.txt", 1), 14),
    ];
    let (shown, arrangement) = group(rows.clone(), GroupBy::Modified, false, &[]);
    assert_eq!(
        labels(&arrangement),
        [
            ("Today", 1),
            ("Yesterday", 1),
            ("Earlier this week", 1),
            ("Earlier this month", 1),
            ("No date", 1)
        ]
    );
    assert_eq!(names(&shown)[0], "today.txt");
    let (_, arrangement) = group(rows, GroupBy::Modified, true, &[]);
    assert_eq!(arrangement.groups()[0].label, "No date");
    // Created dates aren't set: everything is undated.
    let (_, arrangement) = group(sample(), GroupBy::Created, false, &[]);
    assert_eq!(labels(&arrangement), [("No date", 5)]);
}

#[test]
fn lines_put_a_heading_before_each_group() {
    let (_, arrangement) = group(sample(), GroupBy::Type, false, &[]);
    // 0 File folder, 1 Photos, 2 Music, 3 JPG File, 4 a.jpg, 5 TXT File, 6 b.txt, 7 c.txt.
    assert_eq!(arrangement.line_count(), 8);
    let lines: Vec<Line> = (0..9).map(|l| arrangement.line(l)).collect();
    assert_eq!(
        lines,
        [
            Line::Heading(0),
            Line::Item(0),
            Line::Item(1),
            Line::Heading(1),
            Line::Item(2),
            Line::Heading(2),
            Line::Item(3),
            Line::Item(4),
            Line::Past
        ]
    );
    for row in 0..5 {
        assert_eq!(
            arrangement.line(arrangement.line_of_item(row)),
            Line::Item(row)
        );
    }
    assert_eq!(arrangement.rows_on_lines(2, 5), [1, 2]);
    assert_eq!(
        arrangement.group_of_row(2).map(|g| g.label.as_str()),
        Some("JPG File")
    );
}

#[test]
fn a_collapsed_group_keeps_its_heading_but_not_its_items() {
    let (rows, arrangement) = group(sample(), GroupBy::Type, false, &["File folder", "JPG File"]);
    assert_eq!(names(&rows), ["b.txt", "c.txt"]);
    let groups = arrangement.groups();
    assert!(groups[0].collapsed && groups[1].collapsed && !groups[2].collapsed);
    assert_eq!((groups[0].total, groups[0].shown), (2, 0));
    // 0 File folder, 1 JPG File, 2 TXT File, 3 b.txt, 4 c.txt.
    assert_eq!(arrangement.line_count(), 5);
    assert_eq!(arrangement.line(0), Line::Heading(0));
    assert_eq!(arrangement.line(1), Line::Heading(1));
    assert_eq!(arrangement.line(2), Line::Heading(2));
    assert_eq!(arrangement.line(3), Line::Item(0));
    assert_eq!(arrangement.line_of_item(0), 3);
    assert_eq!(arrangement.line_of_item(1), 4);
    assert_eq!(
        arrangement.group_of_row(0).map(|g| g.label.as_str()),
        Some("TXT File")
    );
}

#[test]
fn a_collapsed_group_between_two_open_ones() {
    let (rows, arrangement) = group(sample(), GroupBy::Type, false, &["JPG File"]);
    assert_eq!(names(&rows), ["Photos", "Music", "b.txt", "c.txt"]);
    // 0 File folder, 1 Photos, 2 Music, 3 JPG File, 4 TXT File, 5 b.txt, 6 c.txt.
    assert_eq!(arrangement.line(3), Line::Heading(1));
    assert_eq!(arrangement.line(4), Line::Heading(2));
    assert_eq!(arrangement.line_of_item(1), 2);
    assert_eq!(arrangement.line_of_item(2), 5);
}

#[test]
fn nothing_to_group() {
    let (rows, arrangement) = group(Vec::new(), GroupBy::Size, false, &[]);
    assert!(rows.is_empty());
    assert_eq!(arrangement.line_count(), 0);
    assert_eq!(arrangement.line(0), Line::Past);
}

#[test]
fn groups_turn_round_only_for_the_same_key_the_other_way() {
    use crate::sort::SortKey;
    assert!(!GroupBy::Size.reversed_by(SortKey::Size, false));
    assert!(GroupBy::Size.reversed_by(SortKey::Size, true));
    assert!(!GroupBy::Size.reversed_by(SortKey::Name, true));
    assert!(!GroupBy::Modified.reversed_by(SortKey::Modified, true));
    assert!(GroupBy::Modified.reversed_by(SortKey::Modified, false));
    assert!(GroupBy::Type.reversed_by(SortKey::Type, true));
    assert_eq!(GroupBy::Size.next(), GroupBy::None);
    assert_eq!(
        serde_json::to_string(&GroupBy::Modified).unwrap(),
        "\"modified\""
    );
}

#[test]
fn a_box_over_lines_selects_the_rows_under_it() {
    use crate::box_select::Hit;
    let (_, arrangement) = group(sample(), GroupBy::Type, false, &[]);
    // Lines 2 (Music) to 4 (a.jpg), drawn upwards.
    let lines = Hit {
        items: vec![2, 3, 4],
        anchor: 4,
        cursor: 2,
    };
    assert_eq!(
        arrangement.rows_of_hit(&lines),
        Some(Hit {
            items: vec![1, 2],
            anchor: 2,
            cursor: 1
        })
    );
    // Only a heading.
    let heading = Hit {
        items: vec![3],
        anchor: 3,
        cursor: 3,
    };
    assert_eq!(arrangement.rows_of_hit(&heading), None);
}

/// Items inside a folder opened in the list (task 9) follow that folder into its group, and
/// aren't counted in the heading (it counts the folder's own items).
#[test]
fn items_inside_an_opened_folder_stay_under_it() {
    let inside = |name: &str| Entry {
        within: Some(Arc::from(std::path::Path::new("Photos"))),
        ..Entry::file(name, 5)
    };
    let rows = vec![
        Entry::dir("Photos"),
        inside("x.txt"),
        inside("y.jpg"),
        Entry::file("b.txt", 100),
        Entry::file("a.jpg", 2_000_000),
    ];
    let (rows, arrangement) = group(rows, GroupBy::Type, false, &[]);
    assert_eq!(
        labels(&arrangement),
        [("File folder", 1), ("JPG File", 1), ("TXT File", 1)]
    );
    assert_eq!(names(&rows), ["Photos", "x.txt", "y.jpg", "a.jpg", "b.txt"]);
    assert_eq!(arrangement.groups()[0].shown, 3);
    assert_eq!(arrangement.line(3), Line::Item(2));
    assert_eq!(arrangement.line(4), Line::Heading(1));
}

/// Search results: rows matching as typed with no heading, then "Similar results".
#[test]
fn a_tail_group_follows_rows_without_a_heading() {
    let open = Arrangement::with_tail_group(2, "Similar results".into(), 3, false, 3);
    assert_eq!(open.line_count(), 6);
    assert_eq!(open.line(0), Line::Item(0));
    assert_eq!(open.line(1), Line::Item(1));
    assert_eq!(open.line(2), Line::Heading(0));
    assert_eq!(open.line(3), Line::Item(2));
    assert_eq!(open.line(5), Line::Item(4));
    assert_eq!(open.line(6), Line::Past);
    assert_eq!(open.line_of_item(1), 1);
    assert_eq!(open.line_of_item(2), 3);
    assert_eq!(open.group_of_row(0), None);
    assert_eq!(open.group_of_row(3).map(|g| g.total), Some(3));
    let closed = Arrangement::with_tail_group(2, "Similar results".into(), 3, true, 3);
    assert_eq!(closed.line_count(), 3);
    assert_eq!(closed.line(2), Line::Heading(0));
    assert_eq!(closed.line(3), Line::Past);
    // Nothing matching as typed: the heading comes first.
    let only = Arrangement::with_tail_group(0, "Similar results".into(), 1, false, 1);
    assert_eq!(only.line(0), Line::Heading(0));
    assert_eq!(only.line(1), Line::Item(0));
}

/// Comparing two folders: the lines opposite what only the other one has are no items.
#[test]
fn gaps_take_a_line_but_no_row() {
    let lines = [
        Line::Gap,
        Line::Item(0),
        Line::Gap,
        Line::Gap,
        Line::Item(1),
        Line::Item(2),
        Line::Gap,
        Line::Past,
    ];
    let arrangement = Arrangement::with_gaps(3, vec![0, 2, 3, 6]);
    assert!(!arrangement.is_plain() && !arrangement.is_grouped());
    assert_eq!(arrangement.line_count(), 7);
    for (line, holds) in lines.into_iter().enumerate() {
        assert_eq!(arrangement.line(line), holds, "line {line}");
        if let Line::Item(row) = holds {
            assert_eq!(arrangement.line_of_item(row), line);
        }
    }
    assert_eq!(arrangement.rows_on_lines(2, 6), [1, 2]);
    let only_gaps = Hit {
        items: vec![2, 3],
        anchor: 2,
        cursor: 3,
    };
    assert_eq!(arrangement.rows_of_hit(&only_gaps), None);
}
