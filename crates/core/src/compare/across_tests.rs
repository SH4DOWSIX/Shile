//! Tests for what copying across takes.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use super::super::lines::{Lines, Rules, dates, line_up};
use super::super::look_inside;
use super::*;
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::filter::NameFilter;
use crate::sort::SortOrder;
use crate::visibility::Visibility;

const SHOWN: Visibility = Visibility {
    hidden: false,
    protected: false,
    extensions: true,
};

fn file(name: &str, size: u64, at: u64) -> Entry {
    let mut entry = Entry::file(name, size);
    entry.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(at));
    entry
}

fn folders() -> [PathBuf; 2] {
    [PathBuf::from(r"C:\L"), PathBuf::from(r"E:\R")]
}

fn lined_up(left: &[Entry], right: &[Entry], insides: &Insides, filter: Option<&str>) -> Lines {
    let filter = filter.and_then(NameFilter::new);
    let rules = Rules {
        order: SortOrder::default(),
        hide_same: true,
        visibility: &SHOWN,
        filters: [filter.as_ref(), None],
    };
    line_up(left, right, insides, &rules)
}

fn lists() -> (Vec<Entry>, Vec<Entry>) {
    let left = vec![
        Entry::dir("Trip"),
        file("newer left.txt", 1, 100),
        file("newer right.txt", 1, 0),
        file("odd.txt", 1, 0),
        file("only left.txt", 1, 0),
        file("same.txt", 1, 0),
    ];
    let right = vec![
        Entry::dir("trip"),
        file("newer left.txt", 1, 0),
        file("newer right.txt", 1, 100),
        file("odd.txt", 2, 0),
        file("only right.txt", 1, 0),
        file("same.txt", 1, 0),
    ];
    (left, right)
}

/// What's in the two "Trip" folders, found as the app finds it.
fn insides(left: &[Entry], right: &[Entry]) -> Insides {
    let fs = FakeFs::new();
    fs.add_file(r"C:\L\Trip\a\only left.txt", 1)
        .add_dir(r"E:\R\trip\a")
        .add_file(r"E:\R\trip\only right.txt", 1);
    let (l, r) = (PathBuf::from(r"C:\L\Trip"), PathBuf::from(r"E:\R\trip"));
    let found = look_inside(&l, &r, &fs, &AtomicBool::new(false)).expect("not stopped");
    let lines = lined_up(left, right, &Insides::new(), None);
    let pair = lines.pairs.iter().find(|p| both_folders(p)).expect("Trip");
    Insides::from([("Trip".into(), (dates(pair), found))])
}

fn going(items: &[(&str, &str)]) -> Option<Vec<Going>> {
    let path = PathBuf::from;
    Some(items.iter().map(|(a, b)| (path(a), path(b))).collect())
}

fn names(names: &[&str]) -> HashSet<OsString> {
    names.iter().map(OsString::from).collect()
}

#[test]
fn missing_and_newer_goes_one_way_at_any_depth() {
    let (left, right) = lists();
    let insides = insides(&left, &right);
    let pairs = lined_up(&left, &right, &insides, None).pairs;
    assert_eq!(
        missing_and_newer(&pairs, Side::Left, &folders(), &insides),
        going(&[
            (r"C:\L\Trip\a\only left.txt", r"E:\R\trip\a"),
            (r"C:\L\newer left.txt", r"E:\R"),
            (r"C:\L\only left.txt", r"E:\R"),
        ])
    );
    assert_eq!(
        missing_and_newer(&pairs, Side::Right, &folders(), &insides),
        going(&[
            (r"E:\R\trip\only right.txt", r"C:\L\Trip"),
            (r"E:\R\newer right.txt", r"C:\L"),
            (r"E:\R\only right.txt", r"C:\L"),
        ])
    );
}

#[test]
fn a_filter_limits_it() {
    let (left, right) = lists();
    let insides = insides(&left, &right);
    let pairs = lined_up(&left, &right, &insides, Some("only")).pairs;
    assert_eq!(
        missing_and_newer(&pairs, Side::Left, &folders(), &insides),
        going(&[(r"C:\L\only left.txt", r"E:\R")])
    );
}

#[test]
fn nothing_is_said_before_every_folder_concerned_is_looked_into() {
    let (left, right) = lists();
    let none = Insides::new();
    let pairs = lined_up(&left, &right, &none, None).pairs;
    let both = folders();
    assert_eq!(missing_and_newer(&pairs, Side::Left, &both, &none), None);
    let trip = names(&["Trip", "only left.txt"]);
    assert_eq!(chosen(&pairs, &trip, Side::Left, &both, &none), None);
    // A file picked doesn't wait for the folders.
    let file = names(&["only left.txt"]);
    assert_eq!(
        chosen(&pairs, &file, Side::Left, &both, &none),
        going(&[(r"C:\L\only left.txt", r"E:\R")])
    );
}

#[test]
fn chosen_items_go_unless_they_are_the_same() {
    let (left, right) = lists();
    let insides = insides(&left, &right);
    let pairs = lined_up(&left, &right, &insides, None).pairs;
    let picked = names(&["trip", "newer left.txt", "odd.txt", "same.txt"]);
    // "newer left.txt" is the older one on this side: picked all the same. The folder isn't copied
    // whole.
    assert_eq!(
        chosen(&pairs, &picked, Side::Right, &folders(), &insides),
        going(&[
            (r"E:\R\trip\only right.txt", r"C:\L\Trip"),
            (r"E:\R\newer left.txt", r"C:\L"),
            (r"E:\R\odd.txt", r"C:\L"),
        ])
    );
}
