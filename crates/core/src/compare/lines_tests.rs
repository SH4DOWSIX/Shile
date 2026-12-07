//! Tests for what the two lists show while comparing.

use super::*;
use crate::grouping::Line;

const SHOWN: Visibility = Visibility {
    hidden: false,
    protected: false,
    extensions: true,
};

fn rules() -> Rules<'static> {
    Rules {
        order: SortOrder::default(),
        hide_same: false,
        visibility: &SHOWN,
        filters: [None, None],
    }
}

fn file(name: &str) -> Entry {
    let mut entry = Entry::file(name, 1);
    entry.modified = Some(SystemTime::UNIX_EPOCH);
    entry
}

fn hidden(mut entry: Entry) -> Entry {
    entry.attributes.hidden = true;
    entry
}

fn names(lines: &Lines, at: Side) -> Vec<String> {
    let side = side(lines, at);
    (0..side.arrangement.line_count())
        .map(|line| match side.arrangement.line(line) {
            Line::Item(row) => side.rows[row].name.clone(),
            _ => "-".to_owned(),
        })
        .collect()
}

#[test]
fn both_lists_have_the_same_lines() {
    let left = [file("a"), file("b"), file("d")];
    let right = [file("b"), file("c")];
    let lines = line_up(&left, &right, &Insides::new(), &rules());
    assert_eq!(names(&lines, Side::Left), ["a", "b", "-", "d"]);
    assert_eq!(names(&lines, Side::Right), ["-", "b", "c", "-"]);
    let tally = Tally {
        only_left: 2,
        only_right: 1,
        same: 1,
        ..Tally::default()
    };
    assert_eq!(lines.tally, tally);
    assert!(!lines.tally.all_same());
    let verdicts = side(&lines, Side::Right).verdicts;
    assert_eq!(verdicts, [Verdict::Same, Verdict::OnlyIn(Side::Right)]);
}

#[test]
fn matching_items_can_be_left_out_but_still_count() {
    let mut rules = rules();
    rules.hide_same = true;
    let lines = line_up(
        &[file("a"), file("b")],
        &[file("b")],
        &Insides::new(),
        &rules,
    );
    assert_eq!(names(&lines, Side::Left), ["a"]);
    assert_eq!(lines.tally.same, 1);
}

#[test]
fn an_item_hidden_on_one_side_is_not_called_missing() {
    let left = [hidden(file("a")), hidden(file("b"))];
    let lines = line_up(&left, &[file("a")], &Insides::new(), &rules());
    // "b" is hidden wherever it is; "a" shows on the right, so on the left too.
    assert_eq!(names(&lines, Side::Left), ["a"]);
    assert_eq!(names(&lines, Side::Right), ["a"]);
    assert_eq!(lines.tally.same, 1);
}

#[test]
fn a_filter_on_either_side_filters_both() {
    let filter = NameFilter::new("sun");
    for filters in [[filter.as_ref(), None], [None, filter.as_ref()]] {
        let rules = Rules { filters, ..rules() };
        let left = [file("sunset"), file("boat")];
        let right = [file("sunrise"), file("boat")];
        let lines = line_up(&left, &right, &Insides::new(), &rules);
        assert_eq!(names(&lines, Side::Left), ["-", "sunset"]);
        assert_eq!(names(&lines, Side::Right), ["sunrise", "-"]);
        assert_eq!(lines.tally.same, 0);
    }
}

#[test]
fn a_folders_verdict_counts_until_it_changes() {
    let mut left = [Entry::dir("Trip")];
    let right = [Entry::dir("trip")];
    let inside = Inside {
        verdict: Verdict::Same,
        copies: Vec::new(),
    };
    let insides = Insides::from([("Trip".into(), ((None, None), inside))]);
    let verdict = |left: &[Entry]| {
        let lines = line_up(left, &right, &insides, &rules());
        (lines.pairs[0].verdict, lines.tally.all_same())
    };
    assert_eq!(verdict(&left), (Verdict::Same, true));
    left[0].modified = Some(SystemTime::UNIX_EPOCH);
    assert_eq!(verdict(&left), (Verdict::Pending, false));
}
