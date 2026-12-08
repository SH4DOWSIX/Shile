//! Tests for the folder tree's state: opening, revealing, listings and the rows drawn.

use super::*;
use crate::{Attributes, Entry, EntryKind};

fn loc(path: &str) -> Location {
    Location::parse(path, None).unwrap()
}

fn hidden_dir(name: &str) -> Entry {
    let mut e = Entry::dir(name);
    e.attributes.hidden = true;
    e
}

fn folder_link(name: &str) -> Entry {
    Entry {
        kind: EntryKind::Link,
        attributes: Attributes {
            directory: true,
            ..Attributes::default()
        },
        ..Entry::dir(name)
    }
}

fn names(rows: &[TreeRow]) -> Vec<(usize, &str)> {
    rows.iter().map(|r| (r.depth, r.name.as_str())).collect()
}

fn shown() -> Visibility {
    Visibility::default()
}

#[test]
fn opening_asks_for_a_listing_once_then_shows_folders_in_natural_order() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    assert_eq!(tree.arrow(&c, &shown()), Arrow::Closed);
    assert_eq!(tree.toggle(&c), Some(c.clone()));
    assert_eq!(tree.arrow(&c, &shown()), Arrow::Loading);
    assert!(tree.rows(&c, &shown()).is_empty());
    tree.loaded(
        &c,
        Ok(vec![
            Entry::dir("Users"),
            Entry::file("pagefile.sys", 1),
            Entry::dir("folder10"),
            Entry::dir("folder9"),
            folder_link("Documents and Settings"),
        ]),
    );
    assert_eq!(tree.arrow(&c, &shown()), Arrow::Open);
    let rows = tree.rows(&c, &shown());
    assert_eq!(
        names(&rows),
        vec![
            (1, "Documents and Settings"),
            (1, "folder9"),
            (1, "folder10"),
            (1, "Users"),
        ]
    );
    assert!(rows[0].is_link);
    assert!(!rows[3].is_link);
    assert_eq!(rows[3].location, loc("C:\\Users"));
    assert_eq!(rows[3].arrow, Arrow::Closed);
}

#[test]
fn closing_hides_rows_and_opening_again_rereads_while_keeping_what_is_known() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("A")]));
    assert_eq!(tree.toggle(&c), None);
    assert!(!tree.is_expanded(&c));
    assert!(tree.rows(&c, &shown()).is_empty());
    assert_eq!(tree.toggle(&c), Some(c.clone()));
    // The old list shows until the fresh one arrives.
    assert_eq!(names(&tree.rows(&c, &shown())), vec![(1, "A")]);
    tree.loaded(&c, Ok(vec![Entry::dir("A"), Entry::dir("B")]));
    assert_eq!(names(&tree.rows(&c, &shown())), vec![(1, "A"), (1, "B")]);
}

#[test]
fn opening_twice_while_loading_does_not_list_twice() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    assert!(tree.toggle(&c).is_some());
    tree.toggle(&c); // closed again while loading
    assert_eq!(tree.toggle(&c), None, "still loading from the first time");
}

#[test]
fn nested_open_folders_draw_under_their_parent() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("A"), Entry::dir("B")]));
    let a = loc("C:\\A");
    tree.toggle(&a);
    tree.loaded(&a, Ok(vec![Entry::dir("Inner")]));
    assert_eq!(
        names(&tree.rows(&c, &shown())),
        vec![(1, "A"), (2, "Inner"), (1, "B")]
    );
    // Closing the root hides everything, but A stays open inside it.
    tree.toggle(&c);
    assert!(tree.rows(&c, &shown()).is_empty());
    assert!(tree.is_expanded(&a));
}

#[test]
fn a_folder_without_subfolders_loses_its_arrow() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("Empty")]));
    let empty = loc("C:\\Empty");
    tree.toggle(&empty);
    tree.loaded(&empty, Ok(vec![Entry::file("only a file.txt", 3)]));
    assert_eq!(tree.rows(&c, &shown())[0].arrow, Arrow::None);
    // Closed, it's still known to be empty.
    tree.toggle(&empty);
    assert_eq!(tree.rows(&c, &shown())[0].arrow, Arrow::None);
}

#[test]
fn hidden_folders_follow_the_visibility_switches() {
    let mut tree = FolderTree::new();
    let home = loc("C:\\Users\\me");
    tree.toggle(&home);
    tree.loaded(
        &home,
        Ok(vec![hidden_dir("AppData"), Entry::dir("Documents")]),
    );
    assert_eq!(names(&tree.rows(&home, &shown())), vec![(1, "Documents")]);
    let all = Visibility {
        hidden: true,
        ..Visibility::default()
    };
    assert_eq!(
        names(&tree.rows(&home, &all)),
        vec![(1, "AppData"), (1, "Documents")]
    );
    // A folder whose only subfolder is hidden has no arrow, unless hidden items show.
    let only_hidden = loc("C:\\Users\\me\\Documents");
    tree.toggle(&only_hidden);
    tree.loaded(&only_hidden, Ok(vec![hidden_dir("secret")]));
    assert_eq!(tree.arrow(&only_hidden, &shown()), Arrow::None);
    assert_eq!(tree.arrow(&only_hidden, &all), Arrow::Open);
}

#[test]
fn a_failed_listing_is_reported_while_open_and_retried_on_the_next_open() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("Locked")]));
    let locked = loc("C:\\Locked");
    tree.toggle(&locked);
    tree.loaded(&locked, Err(FsError::AccessDenied));
    let rows = tree.rows(&c, &shown());
    assert_eq!(rows[0].error, Some(FsError::AccessDenied));
    assert_eq!(tree.error(&locked), Some(FsError::AccessDenied));
    tree.toggle(&locked);
    assert_eq!(tree.error(&locked), None, "only reported while open");
    assert_eq!(tree.toggle(&locked), Some(locked.clone()), "tried again");
}

#[test]
fn reveal_opens_every_folder_above_and_lists_the_unread_ones() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("Users")]));
    let to_list = tree.reveal(&loc("C:\\Users\\me\\Documents"));
    // C:\ is already open and read; the two below it need reading.
    assert_eq!(to_list, vec![loc("C:\\Users"), loc("C:\\Users\\me")]);
    assert!(tree.is_expanded(&loc("C:\\Users\\me")));
    assert!(
        !tree.is_expanded(&loc("C:\\Users\\me\\Documents")),
        "the current folder itself stays closed"
    );
    tree.loaded(&loc("C:\\Users"), Ok(vec![Entry::dir("me")]));
    tree.loaded(&loc("C:\\users\\ME"), Ok(vec![Entry::dir("Documents")]));
    assert_eq!(
        names(&tree.rows(&c, &shown())),
        vec![(1, "Users"), (2, "me"), (3, "Documents")]
    );
}

#[test]
fn moving_away_closes_what_reveal_opened_but_not_what_the_user_opened() {
    let mut tree = FolderTree::new();
    tree.reveal(&loc("C:\\Users\\me\\Documents"));
    // The user opens a folder by hand, and closes-and-reopens one reveal opened (now theirs).
    tree.toggle(&loc("C:\\Windows"));
    tree.toggle(&loc("C:\\Users"));
    tree.toggle(&loc("C:\\Users"));
    tree.reveal(&loc("D:\\Games\\Saves"));
    assert!(tree.is_expanded(&loc("D:\\Games")));
    assert!(tree.is_expanded(&loc("C:\\Windows")), "opened by hand");
    assert!(tree.is_expanded(&loc("C:\\Users")), "reopened by hand");
    assert!(!tree.is_expanded(&loc("C:\\Users\\me")), "only revealed");
    assert!(!tree.is_expanded(&loc("C:\\")), "only revealed");
}

#[test]
fn reveal_keeps_folders_still_above_the_new_folder() {
    let mut tree = FolderTree::new();
    tree.reveal(&loc("C:\\Users\\me\\Documents"));
    let to_list = tree.reveal(&loc("C:\\Users\\other"));
    assert!(
        to_list.is_empty(),
        "C:\\ and C:\\Users were already being read"
    );
    assert!(tree.is_expanded(&loc("C:\\Users")));
    assert!(!tree.is_expanded(&loc("C:\\Users\\me")));
}

#[test]
fn a_listing_seen_elsewhere_refreshes_folders_the_tree_knows() {
    let mut tree = FolderTree::new();
    let c = loc("C:\\");
    assert!(
        !tree.listing_seen(&c, &[Entry::dir("A")]),
        "unknown folders are left alone"
    );
    tree.toggle(&c);
    tree.loaded(&c, Ok(vec![Entry::dir("A")]));
    assert!(
        !tree.listing_seen(&c, &[Entry::dir("A"), Entry::file("new.txt", 1)]),
        "a new file changes nothing in the tree"
    );
    assert!(tree.listing_seen(&c, &[Entry::dir("A"), Entry::dir("New")]));
    assert_eq!(names(&tree.rows(&c, &shown())), vec![(1, "A"), (1, "New")]);
    // Known even while closed, so reopening shows the fresh list at once.
    tree.toggle(&c);
    assert!(tree.listing_seen(&c, &[Entry::dir("B")]));
    tree.toggle(&c);
    assert_eq!(names(&tree.rows(&c, &shown())), vec![(1, "B")]);
}

#[test]
fn network_shares_and_computers_work_like_drives() {
    let mut tree = FolderTree::new();
    let to_list = tree.reveal(&loc("\\\\nas\\media\\Films"));
    assert_eq!(to_list, vec![loc("\\\\nas"), loc("\\\\nas\\media")]);
    tree.loaded(&loc("\\\\nas"), Ok(vec![Entry::dir("media")]));
    tree.loaded(&loc("\\\\nas\\media"), Ok(vec![Entry::dir("Films")]));
    let rows = tree.rows(&loc("\\\\nas"), &shown());
    assert_eq!(names(&rows), vec![(1, "media"), (2, "Films")]);
    assert_eq!(rows[1].location, loc("\\\\nas\\media\\Films"));
}

#[test]
fn forgetting_the_reveal_closes_only_what_it_opened() {
    let mut tree = FolderTree::new();
    tree.toggle(&loc("C:\\"));
    tree.reveal(&loc("C:\\Users\\me"));
    tree.forget_reveal();
    assert!(tree.is_expanded(&loc("C:\\")), "opened by hand");
    assert!(!tree.is_expanded(&loc("C:\\Users")));
}

/// Reveals `path` in `tree`, where every folder on the way also holds a folder "other".
fn revealed(tree: &mut FolderTree, path: &str) {
    let current = loc(path);
    let on_the_way: Vec<Location> =
        std::iter::successors(Some(current.clone()), Location::parent).collect();
    for folder in tree.reveal(&current) {
        let next = on_the_way
            .iter()
            .find(|l| l.parent().is_some_and(|p| p.same_folder(&folder)))
            .map(Location::name)
            .unwrap();
        tree.loaded(&folder, Ok(vec![Entry::dir(next), Entry::dir("other")]));
    }
}

#[test]
fn deep_down_the_levels_in_between_are_folded() {
    let (mut tree, c) = (FolderTree::new(), loc("C:\\"));
    revealed(&mut tree, r"C:\a\b\c\d");
    assert!(tree.fold(&c).is_none(), "four levels still fit");
    revealed(&mut tree, r"C:\a\b\c\d\e\f\g");
    let fold = tree.fold(&c).unwrap();
    assert_eq!((fold.count, fold.open), (4, false));
    assert_eq!(fold.above(), &loc(r"C:\a\b\c\d"));
    assert_eq!(
        names(&tree.rows(&c, &shown())),
        [(1, "e"), (2, "f"), (3, "g"), (3, "other"), (2, "other")]
    );
    assert!(tree.fold(&loc("D:\\")).is_none(), "only on its own drive");
    // A click shows them all, another folds them again.
    tree.toggle_fold(&c);
    let rows = tree.rows(&c, &shown());
    assert_eq!(names(&rows)[..2], [(1, "a"), (2, "b")]);
    assert!(rows.iter().any(|r| r.depth == 7 && r.name == "g"));
    tree.toggle_fold(&c);
    assert_eq!(tree.rows(&c, &shown()).len(), 5);
    // Closing the drive hides everything.
    tree.toggle(&c);
    assert!(tree.fold(&c).is_none());
    assert!(tree.rows(&c, &shown()).is_empty());
}

#[test]
fn the_fold_stays_put_while_moving_just_below_it() {
    let mut tree = FolderTree::new();
    let above = |tree: &FolderTree| tree.fold(&loc("C:\\")).map(|f| f.above().to_string());
    revealed(&mut tree, r"C:\a\b\c\d\e");
    assert_eq!(above(&tree).as_deref(), Some(r"C:\a\b"));
    for nearby in [r"C:\a\b\c\d\e\f", r"C:\a\b\c\other"] {
        revealed(&mut tree, nearby);
        assert_eq!(above(&tree).as_deref(), Some(r"C:\a\b"), "{nearby}");
    }
    // Too far below: it starts again from further down.
    revealed(&mut tree, r"C:\a\b\c\d\e\f\g");
    assert_eq!(above(&tree).as_deref(), Some(r"C:\a\b\c\d"));
    // Back up above it, or nowhere: worked out afresh.
    revealed(&mut tree, r"C:\a\b\c");
    assert_eq!(above(&tree), None);
    revealed(&mut tree, r"C:\a\b\c\d\e");
    tree.forget_reveal();
    assert_eq!(above(&tree), None);
}

/// Opens `path` with its arrow; it holds `folders`.
fn open_by_hand(tree: &mut FolderTree, path: &str, folders: &[&str]) {
    if let Some(to_list) = tree.toggle(&loc(path)) {
        tree.loaded(
            &to_list,
            Ok(folders.iter().copied().map(Entry::dir).collect()),
        );
    }
}

/// A tree opened with the arrows alone down to `C:\a\b\c\d\e\f`, each folder also holding "other".
fn opened_by_hand() -> FolderTree {
    let mut tree = FolderTree::new();
    let mut path = String::from("C:\\");
    for next in ["a", "b", "c", "d", "e", "f", "g"] {
        open_by_hand(&mut tree, &path, &[next, "other"]);
        let rows = tree.rows(&loc("C:\\"), &shown());
        assert!(rows.iter().all(|r| r.depth <= 4), "{path}: {rows:?}");
        assert!(rows.iter().any(|r| r.name == next), "{path}: what's in it");
        path = format!("{}\\{next}", path.trim_end_matches('\\'));
    }
    tree
}

#[test]
fn folders_opened_with_the_arrows_fold_too() {
    let (mut tree, c) = (opened_by_hand(), loc("C:\\"));
    assert_eq!(tree.fold(&c).map(|f| f.count), Some(4));
    // Going elsewhere without the tree following changes nothing.
    let rows = tree.rows(&c, &shown());
    tree.forget_reveal();
    assert_eq!(tree.rows(&c, &shown()), rows);
    // Another drive has its own.
    open_by_hand(&mut tree, "D:\\", &["games"]);
    assert!(tree.fold(&loc("D:\\")).is_none());
    assert_eq!(tree.rows(&c, &shown()), rows);
}

#[test]
fn opening_another_part_closes_the_deep_one() {
    let (mut tree, c) = (opened_by_hand(), loc("C:\\"));
    tree.toggle_fold(&c);
    open_by_hand(&mut tree, r"C:\a\b\other", &["x"]);
    assert!(tree.fold(&c).is_none());
    let rows = tree.rows(&c, &shown());
    assert!(rows.iter().all(|r| r.depth <= 4), "{rows:?}");
    assert!(tree.is_expanded(&loc(r"C:\a\b\c")), "not deep: stays open");
    assert!(!tree.is_expanded(&loc(r"C:\a\b\c\d")));
}

#[test]
fn closing_the_folder_the_tree_starts_from_goes_back_up() {
    let (mut tree, c) = (opened_by_hand(), loc("C:\\"));
    tree.toggle(&loc(r"C:\a\b\c\d\e"));
    let fold = tree.fold(&c).unwrap();
    assert_eq!((fold.count, fold.above()), (2, &loc(r"C:\a\b")));
    assert_eq!(
        names(&tree.rows(&c, &shown())),
        [(1, "c"), (2, "d"), (3, "e"), (3, "other"), (2, "other")]
    );
    tree.toggle(&loc(r"C:\a\b\c"));
    assert!(tree.fold(&c).is_none(), "everything fits again");
    assert_eq!(tree.rows(&c, &shown()).len(), 6);
    // Closing one of the levels above, while they show, ends the fold.
    let mut tree = opened_by_hand();
    tree.toggle_fold(&c);
    tree.toggle(&loc(r"C:\a"));
    assert!(tree.fold(&c).is_none());
}

#[test]
fn rows_before_counts_the_fold_and_errors() {
    let mut tree = opened_by_hand();
    let at = |tree: &FolderTree, path: &str| tree.rows_before(&loc(path), &shown());
    assert_eq!(at(&tree, r"C:\a\b\c\d\e"), Some(1));
    assert_eq!(at(&tree, r"C:\a\b\c\d\e\f"), Some(2));
    assert_eq!(at(&tree, r"C:\a"), None, "folded");
    tree.loaded(&loc(r"C:\a\b\c\d\e\f"), Err(FsError::Other("no".into())));
    assert_eq!(at(&tree, r"C:\a\b\c\d\e\other"), Some(4));
}
