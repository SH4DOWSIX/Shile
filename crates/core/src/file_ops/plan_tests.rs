//! Tests for planning: clashes, blocked items and names, found before anything is touched.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::Action;
use super::names::BadName;
use super::plan::{Blocked, Choice, Kind, Request, free_name, free_name_among, plan};
use crate::entry::Entry;
use crate::fake::FakeFs;
use crate::fs::{Fs, FsError};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn sandbox() -> FakeFs {
    let fs = FakeFs::new();
    fs.add_file(r"C:\src\a.txt", 1)
        .add_file(r"C:\src\b.txt", 2)
        .add_file(r"C:\src\sub\c.txt", 3)
        .add_file(r"C:\other\a.txt", 4)
        .add_dir(r"C:\dest");
    fs
}

fn targets(plan: &super::Plan) -> Vec<Option<PathBuf>> {
    plan.steps
        .iter()
        .map(|s| s.action.target().map(Path::to_path_buf))
        .collect()
}

#[test]
fn copy_plans_one_step_per_item_into_the_destination() {
    let fs = sandbox();
    let request = Request::Copy {
        sources: vec![p(r"C:\src\a.txt"), p(r"C:\src\sub")],
        dest: p(r"C:\dest"),
    };
    let plan = plan(&request, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan.kind, Kind::Copy);
    assert_eq!(
        targets(&plan),
        [Some(p(r"C:\dest\a.txt")), Some(p(r"C:\dest\sub"))]
    );
    assert!(
        plan.steps
            .iter()
            .all(|s| s.blocked.is_none() && s.existing.is_none())
    );
    assert!(plan.steps[1].is_folder());
    assert_eq!(plan.clashes().count(), 0);
}

#[test]
fn a_taken_name_is_a_clash_to_ask_about() {
    let fs = sandbox();
    fs.add_file(r"C:\dest\A.TXT", 9);
    let request = Request::Move {
        sources: vec![p(r"C:\src\a.txt"), p(r"C:\src\b.txt")],
        dest: p(r"C:\dest"),
    };
    let mut plan = plan(&request, &fs).unwrap_or_else(|e| panic!("{e}"));
    let clashes: Vec<usize> = plan.clashes().map(|(i, _)| i).collect();
    assert_eq!(clashes, [0]);
    assert_eq!(plan.steps[0].existing.as_ref().map(|e| e.size), Some(9));
    assert_eq!(plan.steps[0].incoming.as_ref().map(|e| e.size), Some(1));
    plan.choose_rest(Choice::KeepBoth);
    assert_eq!(plan.steps[0].choice, Some(Choice::KeepBoth));
    assert_eq!(plan.steps[1].choice, None, "no clash, nothing to choose");
    assert_eq!(plan.clashes().count(), 0);
}

#[test]
fn a_copy_into_its_own_folder_is_named_like_explorer() {
    let fs = sandbox();
    fs.add_file(r"C:\src\a - Copy.txt", 1);
    let request = Request::Copy {
        sources: vec![p(r"C:\src\a.txt"), p(r"C:\src\b.txt")],
        dest: p(r"C:\src"),
    };
    let plan = plan(&request, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        targets(&plan),
        [
            Some(p(r"C:\src\a - Copy (2).txt")),
            Some(p(r"C:\src\b - Copy.txt"))
        ]
    );
    assert_eq!(plan.clashes().count(), 0);
}

#[test]
fn two_items_with_one_name_never_share_a_target() {
    let fs = sandbox();
    let request = Request::Copy {
        sources: vec![p(r"C:\src\a.txt"), p(r"C:\other\a.txt")],
        dest: p(r"C:\dest"),
    };
    let plan = plan(&request, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        targets(&plan),
        [Some(p(r"C:\dest\a.txt")), Some(p(r"C:\dest\a (2).txt"))]
    );
}

#[test]
fn a_folder_cant_go_into_itself_and_a_move_home_does_nothing() {
    let fs = sandbox();
    let into_itself = Request::Copy {
        sources: vec![p(r"C:\src")],
        dest: p(r"C:\SRC\sub"),
    };
    let plan1 = plan(&into_itself, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan1.steps[0].blocked, Some(Blocked::IntoItself));
    assert!(!plan1.has_work());

    // The right-click menu's Paste on the very folder that was copied (or cut).
    for onto_itself in [
        Request::Copy {
            sources: vec![p(r"C:\src")],
            dest: p(r"C:\src"),
        },
        Request::Move {
            sources: vec![p(r"C:\src")],
            dest: p(r"C:\Src"),
        },
    ] {
        let plan = plan(&onto_itself, &fs).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(plan.steps[0].blocked, Some(Blocked::IntoItself));
        assert!(!plan.has_work());
    }

    let home = Request::Move {
        sources: vec![p(r"C:\src\a.txt")],
        dest: p(r"C:\src"),
    };
    let plan2 = plan(&home, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan2.steps[0].blocked, Some(Blocked::AlreadyThere));
}

#[test]
fn missing_and_unreadable_items_are_blocked_not_fatal() {
    let fs = sandbox();
    fs.fail(r"C:\src\b.txt", FsError::AccessDenied);
    let request = Request::Recycle {
        items: vec![
            p(r"C:\src\gone.txt"),
            p(r"C:\src\b.txt"),
            p(r"C:\src\a.txt"),
        ],
    };
    let plan = plan(&request, &fs).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan.steps[0].blocked, Some(Blocked::Missing));
    assert_eq!(
        plan.steps[1].blocked,
        Some(Blocked::Unreadable(FsError::AccessDenied))
    );
    assert_eq!(plan.steps[2].blocked, None);
    assert_eq!(
        plan.steps[2].action,
        Action::Recycle {
            item: p(r"C:\src\a.txt")
        }
    );
}

#[test]
fn an_unreadable_destination_fails_the_whole_plan() {
    let fs = sandbox();
    let request = Request::Copy {
        sources: vec![p(r"C:\src\a.txt")],
        dest: p(r"C:\nowhere"),
    };
    assert_eq!(plan(&request, &fs), Err(FsError::NotFound));
}

#[test]
fn rename_checks_the_name_and_never_takes_another_items() {
    let fs = sandbox();
    let rename = |name: &str| {
        plan(
            &Request::Rename {
                item: p(r"C:\src\a.txt"),
                name: name.to_owned(),
            },
            &fs,
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    assert!(rename("a.txt").steps.is_empty(), "same name: nothing to do");
    assert_eq!(
        rename("a?.txt").steps[0].blocked,
        Some(Blocked::BadName(BadName::BadCharacter('?')))
    );
    let taken = rename("B.txt");
    assert_eq!(taken.steps[0].blocked, Some(Blocked::NameTaken));
    assert_eq!(taken.steps[0].existing.as_ref().map(|e| e.size), Some(2));
    let case_only = rename("A.txt");
    assert_eq!(case_only.steps[0].blocked, None);
    assert_eq!(
        case_only.steps[0].action.target(),
        Some(Path::new(r"C:\src\A.txt"))
    );
    assert_eq!(rename("new.txt").steps[0].blocked, None);
}

#[test]
fn new_items_need_a_free_valid_name() {
    let fs = sandbox();
    fs.add_dir(r"C:\dest\New folder");
    let new = |name: &str| {
        plan(
            &Request::NewFolder {
                parent: p(r"C:\dest"),
                name: name.to_owned(),
            },
            &fs,
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    assert_eq!(new("new FOLDER").steps[0].blocked, Some(Blocked::NameTaken));
    assert_eq!(
        new("CON").steps[0].blocked,
        Some(Blocked::BadName(BadName::Reserved))
    );
    assert_eq!(new("Photos").steps[0].blocked, None);
    assert_eq!(
        free_name(Path::new(r"C:\dest"), "New folder", true, &fs),
        Some("New folder (2)".to_owned())
    );
    assert_eq!(
        free_name(Path::new(r"C:\dest"), "New Text Document.txt", false, &fs),
        Some("New Text Document.txt".to_owned())
    );
}

#[test]
fn a_free_name_is_found_among_listed_items_ignoring_case() {
    let listed = [
        Entry::dir("NEW FOLDER"),
        Entry::file("New text document.txt", 0),
    ];
    // "New folder (2)" is still being made: not listed yet, but taken all the same.
    let taken = listed
        .iter()
        .map(|e| e.real_name().into_owned())
        .chain([OsString::from("New folder (2)")]);
    assert_eq!(
        free_name_among(taken, "New folder", true),
        Some("New folder (3)".to_owned())
    );
    assert_eq!(
        free_name_among(
            listed.iter().map(Entry::real_name),
            "New text document.txt",
            false
        ),
        Some("New text document (2).txt".to_owned())
    );
    assert_eq!(
        free_name_among(Vec::<&str>::new(), "New folder", true),
        Some("New folder".to_owned())
    );
}

#[test]
fn planning_changes_nothing() {
    let fs = sandbox();
    let before = fs.snapshot();
    for request in [
        Request::Copy {
            sources: vec![p(r"C:\src\a.txt")],
            dest: p(r"C:\dest"),
        },
        Request::Delete {
            items: vec![p(r"C:\src")],
        },
    ] {
        assert!(plan(&request, &fs).is_ok());
    }
    assert_eq!(fs.snapshot(), before);
    assert!(
        fs.read_dir(Path::new(r"C:\dest"))
            .is_ok_and(|v| v.is_empty())
    );
}
