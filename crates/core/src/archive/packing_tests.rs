//! Tests for what goes into a new archive, on the fake file system.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use super::Kind;
use super::packing::*;
use crate::entry::{Entry, EntryKind};
use crate::fake::FakeFs;
use crate::file_ops::{names::BadName, paths};
use crate::fs::FsError;

fn taken(names: &[&str]) -> HashSet<OsString> {
    names.iter().map(|n| paths::part(OsStr::new(n))).collect()
}

fn paths_of(items: &[&str]) -> Vec<PathBuf> {
    items.iter().map(PathBuf::from).collect()
}

fn gathered(fs: &FakeFs, items: &[&str]) -> Result<Gathered, Ungathered> {
    gather(&paths_of(items), fs, &|| true)
}

#[test]
fn the_ending_is_added_once() {
    assert_eq!(full_name(" a ", Kind::Zip), "a.zip");
    assert_eq!(full_name("a.ZIP", Kind::Zip), "a.ZIP");
    assert_eq!(full_name("a.zip", Kind::SevenZip), "a.zip.7z");
    assert_eq!(full_name("a.tar", Kind::TarGz), "a.tar.tar.gz");
    assert_eq!(full_name("née", Kind::Zip), "née.zip");
}

#[test]
fn a_bad_or_taken_name_is_told() {
    let there = taken(&["Photos.zip", "b.7z"]);
    let check = |name: &str, kind| check_name(name, kind, &there);
    assert_eq!(check("photos", Kind::Zip), Some(NameProblem::Taken));
    assert_eq!(check("photos", Kind::SevenZip), None);
    let empty = NameProblem::Bad(BadName::Empty);
    assert_eq!(check("  ", Kind::Zip), Some(empty));
    let slash = NameProblem::Bad(BadName::BadCharacter('/'));
    assert_eq!(check("a/b", Kind::Zip), Some(slash));
    assert!(check("con", Kind::Zip).is_some());
}

#[test]
fn the_name_offered_is_free() {
    let there = taken(&["a.tar.gz", "a (2).tar.gz", "a.zip"]);
    assert_eq!(free_base("a", Kind::TarGz, &there), "a (3)");
    assert_eq!(free_base("A", Kind::Zip, &there), "A (2)");
    assert_eq!(free_base("a", Kind::SevenZip, &there), "a");
    // A folder's dot is no ending.
    let there = taken(&["v1.2.zip"]);
    assert_eq!(free_base("v1.2", Kind::Zip, &there), "v1.2 (2)");
}

#[test]
fn it_goes_beside_the_items_and_is_named_after_them() {
    let shown = Path::new(r"C:\d");
    let place = |items: &[&str]| place_for(&paths_of(items), shown);
    assert_eq!(place(&[r"C:\d\a", r"C:\d\b"]), Some(r"C:\d".into()));
    assert_eq!(place(&[r"C:\d\x\a"]), Some(r"C:\d\x".into()));
    assert_eq!(place(&[r"C:\d\x\a", r"C:\d\b"]), Some(r"C:\d".into()));
    assert_eq!(place(&[r"C:\e\a", r"C:\d\b"]), Some(r"C:\e".into()));

    let file = (PathBuf::from(r"C:\d\a.b.txt"), Entry::file("a.b.txt", 1));
    let folder = (PathBuf::from(r"C:\d\v1.2"), Entry::dir("v1.2"));
    let after = |items: &[(PathBuf, Entry)], into: &str| name_after(items, Path::new(into));
    assert_eq!(
        after(std::slice::from_ref(&file), r"C:\d"),
        Some("a.b".into())
    );
    assert_eq!(
        after(std::slice::from_ref(&folder), r"C:\d"),
        Some("v1.2".into())
    );
    let both = [file, folder];
    assert_eq!(after(&both, r"C:\d"), Some("d".into()));
    assert_eq!(after(&both, r"C:\"), None);
}

#[test]
fn an_item_inside_another_one_goes_in_once() {
    let items = [
        (PathBuf::from(r"C:\d\in\a.txt"), Entry::file("a.txt", 1)),
        (PathBuf::from(r"C:\d\in"), Entry::dir("in")),
        (
            PathBuf::from(r"C:\d\inner.txt"),
            Entry::file("inner.txt", 1),
        ),
        (PathBuf::from(r"C:\D\IN"), Entry::dir("IN")),
    ];
    let left = without_nested(&items);
    let left: Vec<_> = left.iter().map(|(path, _)| path.as_path()).collect();
    assert_eq!(left, [Path::new(r"C:\d\in"), Path::new(r"C:\d\inner.txt")]);
}

#[test]
fn folders_are_gathered_to_the_bottom_and_links_left_out() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\d\in\deep\b.txt", 20)
        .add_file(r"C:\d\in\a.txt", 3)
        .add_dir(r"C:\d\in\empty")
        .add_file(r"C:\e\in", 4);
    let link = Entry {
        kind: EntryKind::Link,
        ..Entry::dir("loop")
    };
    fs.add_entry(r"C:\d\in", link);
    let all = gathered(&fs, &[r"C:\d\in", r"C:\e\in"]).expect("gathered");
    let mut places: Vec<_> = all
        .items
        .iter()
        .map(|i| (i.to.as_str(), i.is_folder))
        .collect();
    let at = |to: &str| places.iter().position(|(p, _)| *p == to);
    assert!(at("in") < at("in/deep") && at("in/deep") < at("in/deep/b.txt"));
    places.sort_unstable();
    assert_eq!(
        places,
        [
            ("in", true),
            ("in (2)", false),
            ("in/a.txt", false),
            ("in/deep", true),
            ("in/deep/b.txt", false),
            ("in/empty", true),
        ]
    );
    assert_eq!((all.total.files, all.total.folders), (3, 3));
    assert_eq!((all.total.bytes, all.links), (27, 1));
}

#[test]
fn anything_that_cant_be_read_stops_it() {
    let fs = FakeFs::new();
    fs.add_file(r"C:\d\in\a.txt", 3).add_dir(r"C:\d\in\locked");
    fs.fail(r"C:\d\in\locked", FsError::AccessDenied);
    let locked = PathBuf::from(r"C:\d\in\locked");
    assert_eq!(
        gathered(&fs, &[r"C:\d\in"]),
        Err(Ungathered::Unreadable(locked, FsError::AccessDenied))
    );
    let gone = PathBuf::from(r"C:\d\gone");
    assert_eq!(
        gathered(&fs, &[r"C:\d\gone"]),
        Err(Ungathered::Unreadable(gone, FsError::NotFound))
    );
    let stopped = gather(&paths_of(&[r"C:\d\in"]), &fs, &|| false);
    assert_eq!(stopped, Err(Ungathered::Stopped));
}
