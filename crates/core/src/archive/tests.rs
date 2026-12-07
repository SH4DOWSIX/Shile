//! Tests for archives as folders: where a path enters one, and unsafe or odd lists of items.

use std::path::{Path, PathBuf};

use super::tree::{Item, Tree};
use super::{Kind, is_program, split};

#[test]
fn programs_are_told_from_documents() {
    for name in ["Setup.EXE", "report.pdf.exe", "run.bat", "a.lnk", "x.ps1"] {
        assert!(is_program(name), "{name}");
    }
    for name in ["report.pdf", "exe", "photo.jpg", "notes", "inner.zip"] {
        assert!(!is_program(name), "{name}");
    }
}

fn file(path: &str, size: u64) -> Item {
    Item {
        path: path.to_owned(),
        folder: false,
        size,
        modified: None,
    }
}

fn folder(path: &str) -> Item {
    Item {
        folder: true,
        ..file(path, 0)
    }
}

fn names(tree: &Tree, at: &str) -> Vec<String> {
    let mut names: Vec<_> = tree
        .list(Path::new(at))
        .expect("the folder is there")
        .iter()
        .map(|e| e.name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn kinds_go_by_the_ending() {
    assert_eq!(Kind::of("a.ZIP"), Some(Kind::Zip));
    assert_eq!(Kind::of("a.7z"), Some(Kind::SevenZip));
    assert_eq!(Kind::of("a.tar"), Some(Kind::Tar));
    assert_eq!(Kind::of("a.b.tar.gz"), Some(Kind::TarGz));
    assert_eq!(Kind::of("a.tgz"), Some(Kind::TarGz));
    for other in ["a.gz", "a.docx", "zip", ".zip", "a.zip.part"] {
        assert_eq!(Kind::of(other), None, "{other}");
    }
}

#[test]
fn a_path_splits_at_the_archive() {
    let none = |_: &Path| false;
    let at = split(Path::new(r"C:\d\a.zip\Photos\x"), &none).expect("inside");
    assert_eq!(at.archive, Path::new(r"C:\d\a.zip"));
    assert_eq!(at.inner, Path::new(r"Photos\x"));
    let top = split(Path::new(r"C:\d\a.zip"), &none).expect("inside");
    assert_eq!(top.inner, Path::new(""));
    assert_eq!(split(Path::new(r"C:\d\photos"), &none), None);
    // An archive in an archive is a file of the outer one.
    let nested = split(Path::new(r"C:\a.zip\b.zip"), &none).expect("inside");
    assert_eq!(nested.inner, Path::new("b.zip"));
}

#[test]
fn a_real_folder_named_like_an_archive_is_passed_over() {
    let real = |p: &Path| p == Path::new(r"C:\old.zip");
    assert_eq!(split(Path::new(r"C:\old.zip\x"), &real), None);
    let at = split(Path::new(r"C:\old.zip\new.zip\x"), &real).expect("inside");
    assert_eq!(at.archive, Path::new(r"C:\old.zip\new.zip"));
}

#[test]
fn folders_are_there_whether_listed_or_not() {
    let tree = Tree::build(&[
        file("Photos/beach.jpg", 5),
        folder("Photos/"),
        folder("Empty/"),
        file("read me.txt", 2),
        file(r"Photos\2026\x.jpg", 3),
    ]);
    assert_eq!(names(&tree, ""), ["Empty", "Photos", "read me.txt"]);
    assert_eq!(names(&tree, "Photos"), ["2026", "beach.jpg"]);
    assert_eq!(names(&tree, r"photos\2026"), ["x.jpg"]);
    assert!(names(&tree, "Empty").is_empty());
    assert_eq!((tree.files(), tree.bytes()), (3, 10));
    assert_eq!(tree.list(Path::new("read me.txt")), None);
    assert!(tree.find(Path::new("Photos")).is_some_and(|e| e.is_dir()));
    assert_eq!(
        tree.find(Path::new(r"Photos\BEACH.jpg")).map(|e| e.size),
        Some(5)
    );
}

#[test]
fn nothing_climbs_out_of_the_archive() {
    let tree = Tree::build(&[
        file("../evil.exe", 1),
        file(r"ok\..\..\evil.exe", 1),
        file("/etc/passwd", 1),
        file(r"C:\Windows\x.dll", 1),
        file("", 1),
    ]);
    assert_eq!(tree.placed()[0], None);
    assert_eq!(tree.placed()[1], None);
    assert_eq!(tree.placed()[4], None);
    assert_eq!(names(&tree, ""), ["C_", "etc"]);
    for path in tree.placed().iter().flatten().map(|p| &p.path) {
        assert!(path.is_relative(), "{}", path.display());
        assert!(
            path.components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        );
    }
}

#[test]
fn every_name_is_one_windows_can_hold() {
    let long = "x".repeat(400);
    let odd = [
        "a:b?.txt", "con", "nul.txt", "dots...", "space ", "...", " ", &long,
    ];
    let tree = Tree::build(&odd.map(|name| file(name, 1)));
    assert_eq!(tree.files(), odd.len());
    for name in names(&tree, "") {
        assert_eq!(crate::file_ops::names::check(&name), Ok(()), "{name:?}");
    }
}

#[test]
fn a_long_name_keeps_its_extension() {
    // As long as Windows takes: left alone, until another has the same name.
    let fits = format!("{}.pdf", "x".repeat(251));
    let too_long = format!("{}.pdf", "y".repeat(300));
    let tree = Tree::build(&[file(&fits, 1), file(&fits, 1), file(&too_long, 1)]);
    let names = names(&tree, "");
    assert_eq!(names.len(), 3);
    assert!(names.contains(&fits));
    for name in names {
        assert_eq!(crate::file_ops::names::check(&name), Ok(()), "{name:?}");
        assert!(name.ends_with(".pdf"), "{name:?}");
    }
}

#[test]
fn one_folder_spelled_two_ways_is_one_folder() {
    let tree = Tree::build(&[
        file("Docs/a.txt", 1),
        file("docs/b.txt", 1),
        file("DOCS/Sub/c.txt", 1),
        file("docs/sub/d.txt", 1),
    ]);
    assert_eq!(names(&tree, ""), ["Docs"]);
    let places: Vec<_> = tree.placed().iter().flatten().map(|p| &p.path).collect();
    let expected = [
        r"Docs\a.txt",
        r"Docs\b.txt",
        r"Docs\Sub\c.txt",
        r"Docs\Sub\d.txt",
    ];
    assert_eq!(
        places,
        expected.map(PathBuf::from).iter().collect::<Vec<_>>()
    );
}

#[test]
fn an_absurdly_deep_item_is_left_out() {
    let deep = format!("{}x.txt", "a/".repeat(32_000));
    let tree = Tree::build(&[file(&deep, 1), file("a/b.txt", 1)]);
    assert_eq!(tree.placed()[0], None);
    assert_eq!((tree.files(), tree.folders()), (1, 1));
}

#[test]
fn items_sharing_a_name_are_all_kept() {
    let tree = Tree::build(&[
        file("a.txt", 1),
        file("A.TXT", 2),
        file("both", 3),
        file("both/inside.txt", 4),
    ]);
    assert_eq!(names(&tree, ""), ["A (2).TXT", "a.txt", "both", "both (2)"]);
    assert_eq!(tree.files(), 4);
    let mut places: Vec<PathBuf> = tree
        .placed()
        .iter()
        .flatten()
        .map(|p| p.path.clone())
        .collect();
    places.sort();
    places.dedup();
    assert_eq!(places.len(), 4);
}
