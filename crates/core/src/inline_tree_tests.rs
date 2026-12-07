//! Tests for folders opened inside the details list: opening and closing, listings arriving,
//! folders that go away, the rows woven together, sorting, the show switches and the filter.

use super::*;
use crate::sort::SortKey;

fn rel(path: &str) -> PathBuf {
    PathBuf::from(path)
}

fn order() -> SortOrder {
    SortOrder::default()
}

/// The folder listed: two folders and a file, sorted (folders first).
fn top() -> Vec<Entry> {
    let mut items = vec![
        Entry::dir("Photos"),
        Entry::dir("Music"),
        Entry::file("notes.txt", 10),
    ];
    order().sort(&mut items);
    items
}

/// No folder sizes measured.
fn unmeasured(_: &Path) -> FolderBytes {
    FolderBytes::new()
}

fn ok(items: Vec<Entry>) -> Result<Vec<Entry>, ()> {
    Ok(items)
}

/// Each row as (depth, name).
fn shown(rows: &[Entry]) -> Vec<(usize, &str)> {
    rows.iter().map(|e| (e.depth(), e.name.as_str())).collect()
}

fn photos_open() -> InlineTree {
    let mut tree = InlineTree::default();
    assert!(tree.open(rel("Photos")));
    tree.loaded(
        &rel("Photos"),
        ok(vec![
            Entry::file("b.jpg", 1),
            Entry::dir("2025"),
            Entry::file("a.jpg", 1),
        ]),
        order(),
        unmeasured,
    );
    tree
}

#[test]
fn nothing_open_gives_the_folder_as_it_is() {
    let tree = InlineTree::default();
    let rows = tree.rows(&top(), &Visibility::default(), None);
    assert_eq!(
        shown(&rows),
        [(0, "Music"), (0, "Photos"), (0, "notes.txt")]
    );
    assert!(tree.is_empty());
}

#[test]
fn an_open_folder_shows_its_items_under_it_sorted_and_indented() {
    let tree = photos_open();
    let rows = tree.rows(&top(), &Visibility::default(), None);
    assert_eq!(
        shown(&rows),
        [
            (0, "Music"),
            (0, "Photos"),
            (1, "2025"),
            (1, "a.jpg"),
            (1, "b.jpg"),
            (0, "notes.txt")
        ]
    );
    // They know where they are.
    assert_eq!(
        rows[3].path_in(Path::new(r"C:\d")),
        PathBuf::from(r"C:\d\Photos\a.jpg")
    );
}

#[test]
fn opening_asks_for_a_listing_once_and_shows_a_loading_arrow_until_it_comes() {
    let mut tree = InlineTree::default();
    let vis = Visibility::default();
    let photos = &top()[1];
    assert_eq!(tree.arrow(photos, &vis), Some(Arrow::Closed));
    assert!(tree.open(rel("Photos")));
    assert!(!tree.open(rel("Photos")));
    assert_eq!(tree.arrow(photos, &vis), Some(Arrow::Loading));
    // Nothing under it yet.
    assert_eq!(tree.rows(&top(), &vis, None).len(), 3);
    tree.loaded(
        &rel("Photos"),
        ok(vec![Entry::file("a.jpg", 1)]),
        order(),
        unmeasured,
    );
    assert_eq!(tree.arrow(photos, &vis), Some(Arrow::Open));
    // Files have no arrow.
    assert_eq!(tree.arrow(&top()[2], &vis), None);
}

#[test]
fn an_empty_folder_shows_no_arrow_once_listed() {
    let mut tree = InlineTree::default();
    let vis = Visibility::default();
    tree.open(rel("Music"));
    let mut hidden = Entry::file("desktop.ini", 1);
    hidden.attributes.hidden = true;
    tree.loaded(&rel("Music"), ok(vec![hidden]), order(), unmeasured);
    assert_eq!(tree.arrow(&top()[0], &vis), Some(Arrow::Empty));
    let all = Visibility {
        hidden: true,
        ..vis
    };
    assert_eq!(tree.arrow(&top()[0], &all), Some(Arrow::Open));
}

#[test]
fn folders_open_inside_open_folders() {
    let mut tree = photos_open();
    assert!(tree.open(rel(r"Photos\2025")));
    tree.loaded(
        &rel(r"Photos\2025"),
        ok(vec![Entry::file("x.png", 1)]),
        order(),
        unmeasured,
    );
    let rows = tree.rows(&top(), &Visibility::default(), None);
    assert_eq!(
        shown(&rows)[1..5],
        [(0, "Photos"), (1, "2025"), (2, "x.png"), (1, "a.jpg")]
    );
    assert_eq!(
        rows[3].path_in(Path::new(r"C:\d")),
        PathBuf::from(r"C:\d\Photos\2025\x.png")
    );
}

#[test]
fn closing_a_folder_closes_what_was_opened_inside_it() {
    let mut tree = photos_open();
    tree.open(rel(r"Photos\2025"));
    tree.open(rel("Music"));
    tree.close(&rel("Photos"));
    assert_eq!(
        tree.open_folders().collect::<Vec<_>>(),
        [Path::new("Music")]
    );
    // A folder whose name only starts the same is another folder.
    let mut tree = InlineTree::default();
    tree.open(rel("Photo"));
    tree.open(rel("Photos"));
    tree.close(&rel("Photo"));
    assert!(tree.is_open(&rel("Photos")));
}

#[test]
fn a_listing_for_a_folder_closed_meanwhile_is_ignored() {
    let mut tree = InlineTree::default();
    tree.open(rel("Photos"));
    tree.close(&rel("Photos"));
    assert!(!tree.loaded(
        &rel("Photos"),
        ok(vec![Entry::file("a.jpg", 1)]),
        order(),
        unmeasured
    ));
    assert!(tree.is_empty());
}

#[test]
fn a_folder_that_cant_be_listed_closes() {
    let mut tree = InlineTree::default();
    tree.open(rel("Photos"));
    assert!(tree.loaded(
        &rel("Photos"),
        Err::<Vec<Entry>, _>("access denied"),
        order(),
        unmeasured
    ));
    assert!(!tree.is_open(&rel("Photos")));
}

#[test]
fn a_folder_gone_from_the_listing_is_forgotten_with_whats_open_inside() {
    let mut tree = photos_open();
    tree.open(rel(r"Photos\2025"));
    tree.open(rel("Music"));
    // Photos was renamed: the folder's listing no longer holds it.
    let renamed = vec![Entry::dir("Music"), Entry::dir("Pictures")];
    assert!(tree.forget_missing(&renamed));
    assert_eq!(
        tree.open_folders().collect::<Vec<_>>(),
        [Path::new("Music")]
    );
    assert!(!tree.forget_missing(&renamed));
    // A file now has a folder's old name: it doesn't count.
    tree.open(rel("Music"));
    assert!(tree.forget_missing(&[Entry::file("Music", 1)]));
}

#[test]
fn a_folder_gone_from_its_parents_new_listing_is_forgotten() {
    let mut tree = photos_open();
    tree.open(rel(r"Photos\2025"));
    tree.loaded(
        &rel("Photos"),
        ok(vec![Entry::file("a.jpg", 1)]),
        order(),
        unmeasured,
    );
    assert!(!tree.is_open(&rel(r"Photos\2025")));
    assert!(tree.is_open(&rel("Photos")));
}

#[test]
fn the_sort_order_applies_inside_and_follows_a_change() {
    let mut tree = photos_open();
    let by_name_down = SortOrder::default().clicked(SortKey::Name, false, false);
    assert!(by_name_down.descending);
    tree.resort(by_name_down, unmeasured);
    let mut folder = top();
    by_name_down.sort(&mut folder);
    let rows = tree.rows(&folder, &Visibility::default(), None);
    let photos = rows.iter().position(|e| e.name == "Photos").unwrap();
    assert_eq!(
        shown(&rows)[photos + 1..photos + 4],
        [(1, "2025"), (1, "b.jpg"), (1, "a.jpg")]
    );
}

#[test]
fn hidden_items_stay_hidden_inside() {
    let mut tree = InlineTree::default();
    tree.open(rel("Photos"));
    let mut hidden = Entry::file("thumbs.db", 1);
    hidden.attributes.hidden = true;
    tree.loaded(
        &rel("Photos"),
        ok(vec![hidden, Entry::file("a.jpg", 1)]),
        order(),
        unmeasured,
    );
    let rows = tree.rows(&top(), &Visibility::default(), None);
    assert!(!rows.iter().any(|e| e.name == "thumbs.db"));
    let all = Visibility {
        hidden: true,
        ..Visibility::default()
    };
    assert!(
        tree.rows(&top(), &all, None)
            .iter()
            .any(|e| e.name == "thumbs.db")
    );
}

#[test]
fn a_hidden_open_folder_hides_what_is_inside_it_too() {
    let mut tree = InlineTree::default();
    let mut secret = Entry::dir("Secret");
    secret.attributes.hidden = true;
    tree.open(rel("Secret"));
    tree.loaded(
        &rel("Secret"),
        ok(vec![Entry::file("a.txt", 1)]),
        order(),
        unmeasured,
    );
    let rows = tree.rows(&[secret], &Visibility::default(), None);
    assert!(rows.is_empty());
}

#[test]
fn the_filter_applies_inside_and_keeps_the_folder_of_a_match() {
    let tree = photos_open();
    let filter = NameFilter::new("a.jpg").unwrap();
    let rows = tree.rows(&top(), &Visibility::default(), Some(&filter));
    // "Photos" doesn't match, but holds a match, so it shows above it.
    assert_eq!(shown(&rows), [(0, "Photos"), (1, "a.jpg")]);
    let filter = NameFilter::new("notes").unwrap();
    let rows = tree.rows(&top(), &Visibility::default(), Some(&filter));
    assert_eq!(shown(&rows), [(0, "notes.txt")]);
}

#[test]
fn sorting_by_size_inside_uses_the_measured_folder_sizes() {
    let by_size = SortOrder::new(SortKey::Size, false);
    let measured = |relative: &Path| {
        if relative == Path::new("Photos") {
            FolderBytes::from([
                ("big".to_owned(), 5_000_000_000),
                ("small".to_owned(), 1_000),
            ])
        } else {
            FolderBytes::new()
        }
    };
    let mut tree = InlineTree::default();
    tree.open(rel("Photos"));
    tree.loaded(
        &rel("Photos"),
        ok(vec![Entry::dir("big"), Entry::dir("small")]),
        by_size,
        measured,
    );
    let inside = |tree: &InlineTree| -> Vec<String> {
        let items = tree.listing(&rel("Photos")).unwrap();
        items.iter().map(|e| e.name.clone()).collect()
    };
    assert_eq!(inside(&tree), ["small", "big"]);
    // Sizes measured only later: the resort puts them in order.
    let mut tree = InlineTree::default();
    tree.open(rel("Photos"));
    tree.loaded(
        &rel("Photos"),
        ok(vec![Entry::dir("big"), Entry::dir("small")]),
        by_size,
        unmeasured,
    );
    assert_eq!(inside(&tree), ["big", "small"]);
    tree.resort(by_size, measured);
    assert_eq!(inside(&tree), ["small", "big"]);
}
