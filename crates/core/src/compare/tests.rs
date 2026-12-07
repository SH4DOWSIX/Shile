//! Tests for comparing two folders, on the fake disk.

use super::*;
use crate::fake::FakeFs;
use crate::fs::FsError;

const L: &str = r"D:\Photos";
const R: &str = r"E:\Backup";

fn file(name: &str, size: u64, secs: u64) -> Entry {
    let mut entry = Entry::file(name, size);
    entry.modified =
        Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + secs));
    entry
}

fn link(name: &str) -> Entry {
    let mut entry = Entry::dir(name);
    entry.kind = EntryKind::Link;
    entry
}

fn verdict(left: Entry, right: Entry) -> Verdict {
    let pairs = pair(&[left], &[right]);
    assert_eq!(pairs.len(), 1);
    pairs[0].verdict
}

fn inside(fs: &FakeFs) -> Inside {
    look_inside(Path::new(L), Path::new(R), fs, &AtomicBool::new(false)).unwrap()
}

#[test]
fn files_are_judged_by_size_and_date() {
    let a = || file("a", 5, 100);
    assert_eq!(verdict(a(), file("a", 5, 100)), Verdict::Same);
    // A USB stick's rounded date is the same date.
    assert_eq!(verdict(a(), file("a", 5, 102)), Verdict::Same);
    assert_eq!(verdict(a(), file("a", 5, 103)), Verdict::Newer(Side::Right));
    assert_eq!(verdict(a(), file("a", 9, 50)), Verdict::Newer(Side::Left));
    assert_eq!(verdict(a(), file("a", 9, 100)), Verdict::Differs);
}

#[test]
fn what_cannot_be_told_is_never_the_same() {
    assert_eq!(
        verdict(Entry::file("a", 5), file("a", 5, 1)),
        Verdict::Unsure
    );
    assert_eq!(
        verdict(Entry::file("a", 5), file("a", 6, 1)),
        Verdict::Differs
    );
    assert_eq!(verdict(link("a"), link("a")), Verdict::Unsure);
    assert_eq!(verdict(link("a"), Entry::dir("a")), Verdict::Unsure);
    assert_eq!(
        verdict(file("a", 5, 1), Entry::dir("a")),
        Verdict::OtherKind
    );
    assert_eq!(verdict(Entry::dir("a"), Entry::dir("a")), Verdict::Pending);
}

#[test]
fn names_match_as_windows_matches_them() {
    assert_eq!(
        verdict(file("Sunset.JPG", 5, 1), file("sunset.jpg", 5, 1)),
        Verdict::Same
    );
    // Both "a" and "A" on the left: the exact name is matched first, whatever the order.
    let pairs = pair(&[file("a", 1, 1), file("A", 2, 1)], &[file("A", 2, 1)]);
    let found: Vec<_> = pairs.iter().map(|p| p.verdict).collect();
    assert_eq!(found, [Verdict::OnlyIn(Side::Left), Verdict::Same]);
}

#[test]
fn every_item_has_one_row_in_the_lists_order() {
    let left = [file("b", 1, 1), file("d", 1, 1)];
    let right = [file("c", 1, 1), file("b", 1, 1), file("a", 1, 1)];
    let mut pairs = pair(&left, &right);
    sort(&mut pairs, SortOrder::default());
    let rows: Vec<_> = pairs
        .iter()
        .map(|p| {
            let name = |side| p.on(side).map(|e| e.name.as_str());
            (name(Side::Left), name(Side::Right))
        })
        .collect();
    assert_eq!(
        rows,
        [
            (None, Some("a")),
            (Some("b"), Some("b")),
            (None, Some("c")),
            (Some("d"), None),
        ]
    );
}

#[test]
fn differences_are_found_at_any_depth() {
    let fs = FakeFs::new();
    let (l_trip, r_trip) = (format!(r"{L}\trip"), format!(r"{R}\trip"));
    fs.add_entry(&l_trip, file("same.jpg", 5, 1))
        .add_entry(&r_trip, file("same.jpg", 5, 1))
        .add_entry(&l_trip, file("notes.txt", 5, 90))
        .add_entry(&r_trip, file("notes.txt", 4, 1))
        .add_entry(&r_trip, file("map.png", 7, 1))
        .add_file(format!(r"{L}\new\deep\x.jpg"), 3);
    let found = inside(&fs);
    assert_eq!(found.verdict, Verdict::Differs);
    let copy = |from: String, to, into: &str, replaces| Copy {
        from: from.into(),
        to,
        into: into.into(),
        replaces,
    };
    let wanted = [
        // A folder missing as a whole is one copy.
        copy(format!(r"{L}\new"), Side::Right, R, false),
        copy(format!(r"{l_trip}\notes.txt"), Side::Right, &r_trip, true),
        copy(format!(r"{r_trip}\map.png"), Side::Left, &l_trip, false),
    ];
    assert_eq!(found.copies.len(), wanted.len());
    assert!(wanted.iter().all(|w| found.copies.contains(w)));
}

#[test]
fn equal_folders_are_the_same() {
    let fs = FakeFs::new();
    for root in [L, R] {
        fs.add_entry(format!(r"{root}\a\b"), file("x", 5, 1))
            .add_dir(format!(r"{root}\empty"));
    }
    let same = Inside {
        verdict: Verdict::Same,
        copies: Vec::new(),
    };
    assert_eq!(inside(&fs), same);
}

#[test]
fn an_unreadable_folder_is_not_an_empty_one() {
    let fs = FakeFs::new();
    fs.add_entry(format!(r"{L}\a"), file("x", 5, 1))
        .add_dir(format!(r"{R}\a"))
        .fail(format!(r"{R}\a"), FsError::AccessDenied);
    let found = inside(&fs);
    assert_eq!(found.verdict, Verdict::Unsure);
    assert!(found.copies.is_empty());
}

#[test]
fn a_clash_with_neither_newer_suggests_no_copy() {
    let fs = FakeFs::new();
    fs.add_entry(L, file("x", 5, 1))
        .add_entry(R, file("x", 6, 1));
    let found = inside(&fs);
    assert_eq!(found.verdict, Verdict::Differs);
    assert!(found.copies.is_empty());
}

#[test]
fn stopping_gives_nothing() {
    let fs = FakeFs::new();
    fs.add_dir(L).add_dir(R);
    let stop = AtomicBool::new(true);
    assert_eq!(look_inside(Path::new(L), Path::new(R), &fs, &stop), None);
}

#[test]
fn a_folder_is_not_compared_with_itself_or_its_inside() {
    let can = |a, b| can_compare(Path::new(a), Path::new(b));
    assert!(can(L, R));
    assert!(can(r"D:\Photos", r"D:\Photos 2"));
    assert!(!can(r"D:\Photos", r"d:\photos\"));
    assert!(!can(r"D:\Photos", r"D:\Photos\2026"));
    assert!(!can(r"D:\Photos\2026", r"D:\Photos"));
}

#[test]
fn the_other_side_follows_only_where_it_can() {
    let go = |from: &str, to: &str, other: &str| {
        let on_left = (Path::new(L), Path::new(from), Path::new(to));
        opposite(on_left, (Path::new(R), Path::new(other)), |name| {
            name == "trip"
        })
    };
    let (l_trip, r_trip) = (r"D:\Photos\trip", r"E:\Backup\trip");
    assert_eq!(go(L, l_trip, R), Some(r_trip.into()));
    assert_eq!(go(l_trip, L, r_trip), Some(R.into()));
    assert_eq!(go(r"D:\Photos\a\b", L, r"E:\Backup\a\b"), Some(R.into()));
    // Only on one side, two steps down, above where it started, elsewhere.
    assert_eq!(go(L, r"D:\Photos\new", R), None);
    assert_eq!(go(L, r"D:\Photos\x\trip", R), None);
    assert_eq!(go(L, r"D:\", R), None);
    assert_eq!(go(L, r"C:\trip", R), None);
}
