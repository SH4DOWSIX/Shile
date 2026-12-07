//! Tests for choosing what to extract and where it goes.

use std::path::{Path, PathBuf};

use super::picking::{Picked, Wanted, pick};
use super::stem;
use super::tree::{Item, Tree};

fn tree(paths: &[&str]) -> Tree {
    let items: Vec<Item> = paths
        .iter()
        .map(|path| Item {
            path: (*path).to_owned(),
            folder: path.ends_with('/'),
            size: if path.ends_with('/') { 0 } else { 10 },
            modified: None,
        })
        .collect();
    Tree::build(&items)
}

fn files(picked: &Picked) -> Vec<String> {
    picked
        .files
        .iter()
        .map(|f| f.to.to_string_lossy().replace('\\', "/"))
        .collect()
}

fn items(paths: &[&str]) -> Wanted {
    Wanted::Items(paths.iter().map(PathBuf::from).collect())
}

#[test]
fn everything_goes_into_a_new_folder_or_straight_in() {
    let tree = tree(&["a.txt", "Photos/b.jpg", "Empty/"]);
    let wrapped = pick(&tree, &Wanted::All, Some("Holiday"));
    assert_eq!(files(&wrapped), ["Holiday/a.txt", "Holiday/Photos/b.jpg"]);
    assert_eq!(wrapped.top, ["Holiday"]);
    assert_eq!(wrapped.bytes, 20);
    assert!(
        wrapped
            .folders
            .contains(&Path::new("Holiday").join("Empty"))
    );
    // Every folder comes after the one it's in.
    for (i, folder) in wrapped.folders.iter().enumerate() {
        let parent = folder.parent().expect("relative");
        assert!(parent.as_os_str().is_empty() || wrapped.folders[..i].iter().any(|f| f == parent));
    }
    let straight = pick(&tree, &Wanted::All, None);
    assert_eq!(files(&straight), ["a.txt", "Photos/b.jpg"]);
    let mut top = straight.top.clone();
    top.sort();
    assert_eq!(top, ["Empty", "Photos", "a.txt"]);
}

#[test]
fn a_folder_of_the_same_name_isnt_wrapped_twice() {
    let own = tree(&["holiday/a.txt", "holiday/b.txt"]);
    assert_eq!(
        files(&pick(&own, &Wanted::All, Some("Holiday"))),
        ["holiday/a.txt", "holiday/b.txt"]
    );
    let other = tree(&["trip/a.txt"]);
    let wrapped = pick(&other, &Wanted::All, Some("Holiday"));
    assert_eq!(files(&wrapped), ["Holiday/trip/a.txt"]);
}

#[test]
fn chosen_items_arrive_without_the_folders_theyre_in() {
    let tree = tree(&["x/y/a.txt", "x/y/deep/b.txt", "x/c.txt", "z/a.txt"]);
    let picked = pick(&tree, &items(&[r"X\Y"]), None);
    assert_eq!(files(&picked), ["Y/a.txt", "Y/deep/b.txt"]);
    // Two of the same name, from different folders (search results).
    let both = pick(&tree, &items(&[r"x\y\a.txt", r"z\a.txt"]), None);
    assert_eq!(files(&both), ["a.txt", "a (2).txt"]);
    assert_eq!(both.top, ["a.txt", "a (2).txt"]);
    // One inside another chosen one comes once.
    let nested = pick(&tree, &items(&["x", r"x\c.txt"]), None);
    assert_eq!(nested.files.len(), 3);
    assert_eq!(nested.top, ["x"]);
    assert!(pick(&tree, &items(&["nope"]), None).is_empty());
}

#[test]
fn nothing_ever_lands_outside() {
    let hostile = tree(&[
        "../up.txt",
        "a/../../up.txt",
        "C:/Windows/x.dll",
        "/root.txt",
        r"\\server\share\y.txt",
        "ok/CON",
        "ok/trailing. ",
        "ok/note.txt:stream",
    ]);
    for into in [None, Some("New"), Some("CON"), Some("..")] {
        let picked = pick(&hostile, &Wanted::All, into);
        let all = picked.files.iter().map(|f| &f.to).chain(&picked.folders);
        for path in all {
            for part in path.components() {
                let std::path::Component::Normal(name) = part else {
                    panic!("{path:?} isn't plain names");
                };
                let name = name.to_str().expect("text");
                assert!(crate::file_ops::names::check(name).is_ok(), "{name}");
            }
        }
        assert_eq!(picked.files.len(), 6);
    }
}

#[test]
fn the_new_folder_is_named_after_the_archive() {
    assert_eq!(stem("Holiday.zip"), "Holiday");
    assert_eq!(stem("Holiday.TAR.GZ"), "Holiday");
    assert_eq!(stem("v1.2.tgz"), "v1.2");
    assert_eq!(stem("odd .zip"), "odd");
    assert_eq!(stem("photos"), "photos");
}
