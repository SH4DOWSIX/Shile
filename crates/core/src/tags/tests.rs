//! Tests for tags: putting them on, following changes, and the file they're kept in.

use std::path::{Path, PathBuf};

use super::*;
use crate::file_ops::Change;

const TAX: &str = r"C:\docs\Tax.pdf";

fn p(path: &str) -> &Path {
    Path::new(path)
}

fn tagged(list: &[(&str, Tag)]) -> Tags {
    let mut tags = Tags::default();
    for (path, tag) in list {
        tags.set([p(path)], *tag, true);
    }
    tags
}

fn on(tags: &Tags, path: &str) -> Vec<Tag> {
    tags.of(p(path)).iter().collect()
}

fn moved(from: &str, to: &str) -> Change {
    Change::Moved {
        from: from.into(),
        to: to.into(),
    }
}

fn recycled(path: &str) -> Change {
    Change::Recycled {
        from: path.into(),
        bin_id: "bin".into(),
    }
}

#[test]
fn several_tags_go_on_and_off_whatever_the_letter_case() {
    let mut tags = tagged(&[(TAX, Tag::Blue), (r"c:\DOCS\tax.pdf", Tag::Red)]);
    assert_eq!(on(&tags, TAX), [Tag::Red, Tag::Blue]);
    assert_eq!(tags.count(Tag::Red), 1);
    tags.set([p(TAX)], Tag::Red, false);
    assert_eq!(on(&tags, TAX), [Tag::Blue]);
    tags.clear([p(TAX)]);
    assert!(tags.is_empty());
}

#[test]
fn the_tags_on_all_of_several_items() {
    let tags = tagged(&[(TAX, Tag::Blue), (TAX, Tag::Red), (r"C:\b", Tag::Red)]);
    let all: Vec<Tag> = tags.on_all([p(TAX), p(r"C:\b")]).iter().collect();
    assert_eq!(all, [Tag::Red]);
    assert!(tags.on_all([p(TAX), p(r"C:\none")]).is_empty());
    assert!(tags.on_all([]).is_empty());
}

#[test]
fn a_rename_takes_the_tags_along() {
    let mut tags = tagged(&[(TAX, Tag::Red)]);
    tags.follow(&[moved(r"c:\docs\tax.pdf", r"C:\docs\Tax 2026.pdf")]);
    assert!(on(&tags, TAX).is_empty());
    assert_eq!(on(&tags, r"C:\docs\Tax 2026.pdf"), [Tag::Red]);
    // Only its letter case.
    tags.follow(&[moved(r"C:\docs\Tax 2026.pdf", r"C:\docs\TAX 2026.pdf")]);
    assert_eq!(tags.items().next().unwrap().path, r"C:\docs\TAX 2026.pdf");
}

#[test]
fn a_folder_takes_everything_inside_it_along_and_nothing_else() {
    let mut tags = tagged(&[
        (r"C:\docs", Tag::Green),
        (r"C:\docs\a\b.txt", Tag::Red),
        (r"C:\docs 2\c.txt", Tag::Blue),
        (r"C:\docs-old", Tag::Blue),
    ]);
    tags.follow(&[moved(r"C:\docs", r"D:\kept\docs")]);
    assert_eq!(on(&tags, r"D:\kept\docs"), [Tag::Green]);
    assert_eq!(on(&tags, r"D:\kept\docs\a\b.txt"), [Tag::Red]);
    assert_eq!(on(&tags, r"C:\docs 2\c.txt"), [Tag::Blue]);
    assert_eq!(on(&tags, r"C:\docs-old"), [Tag::Blue]);
    assert_eq!(tags.items().count(), 4);
}

#[test]
fn names_that_swap_places_swap_their_tags() {
    let mut tags = tagged(&[(r"C:\a", Tag::Red), (r"C:\b", Tag::Blue)]);
    tags.follow(&[moved(r"C:\a", r"C:\b"), moved(r"C:\b", r"C:\a")]);
    assert_eq!(on(&tags, r"C:\a"), [Tag::Blue]);
    assert_eq!(on(&tags, r"C:\b"), [Tag::Red]);
    // Names that shift along, the last one first.
    tags.follow(&[moved(r"C:\b", r"C:\c"), moved(r"C:\a", r"C:\b")]);
    assert_eq!(on(&tags, r"C:\c"), [Tag::Red]);
    assert_eq!(on(&tags, r"C:\b"), [Tag::Blue]);
}

#[test]
fn the_recycle_bin_keeps_tags_for_the_item_not_for_its_name() {
    let mut tags = tagged(&[(TAX, Tag::Red), (r"C:\docs\new.pdf", Tag::Blue)]);
    // Replaced by another file, then that undone.
    tags.follow(&[recycled(TAX), moved(r"C:\docs\new.pdf", TAX)]);
    assert_eq!(on(&tags, TAX), [Tag::Blue]);
    assert_eq!(tags.count(Tag::Red), 0);
    tags.follow(&[
        moved(TAX, r"C:\docs\new.pdf"),
        Change::Restored(PathBuf::from(TAX)),
    ]);
    assert_eq!(on(&tags, TAX), [Tag::Red]);
    assert_eq!(on(&tags, r"C:\docs\new.pdf"), [Tag::Blue]);
}

#[test]
fn a_binned_folder_brings_back_the_tags_inside_it() {
    let mut tags = tagged(&[(TAX, Tag::Red)]);
    tags.follow(&[recycled(r"C:\docs")]);
    assert!(on(&tags, TAX).is_empty());
    // They're still known after a restart.
    let json = serde_json::to_string(&tags).unwrap();
    let mut tags: Tags = serde_json::from_str(&json).unwrap();
    tags.follow(&[Change::Restored(PathBuf::from(r"C:\docs"))]);
    assert_eq!(on(&tags, TAX), [Tag::Red]);
}

#[test]
fn deleting_for_good_forgets_the_tags() {
    let mut tags = tagged(&[(TAX, Tag::Red), (r"C:\b", Tag::Red)]);
    tags.follow(&[Change::Deleted(PathBuf::from(r"C:\docs"))]);
    assert_eq!(tags.items().count(), 1);
}

#[test]
fn a_merged_folder_keeps_the_tags_of_what_moved_out_first() {
    let mut tags = tagged(&[(r"C:\from\x", Tag::Red), (r"C:\from", Tag::Blue)]);
    tags.follow(&[moved(r"C:\from\x", r"C:\to\x"), recycled(r"C:\from")]);
    assert_eq!(on(&tags, r"C:\to\x"), [Tag::Red]);
    assert_eq!(tags.items().count(), 1);
}

fn look(path: &str, id: Option<&str>, found: Found) -> Checked {
    Checked {
        path: path.into(),
        id: id.map(str::to_owned),
        found,
    }
}

#[test]
fn an_item_another_program_moved_is_found_by_its_number() {
    let mut tags = tagged(&[(TAX, Tag::Red)]);
    tags.checked(&[look(TAX, None, Found::Here(Some("7".into())))]);
    tags.checked(&[look(TAX, Some("7"), Found::Moved(r"C:\new\Tax.pdf".into()))]);
    assert_eq!(on(&tags, r"C:\new\Tax.pdf"), [Tag::Red]);
    assert!(on(&tags, TAX).is_empty());
    // Two that changed places: each look stands for the item as it was.
    let mut tags = tagged(&[(r"C:\a", Tag::Red), (r"C:\b", Tag::Blue)]);
    tags.checked(&[
        look(r"C:\a", None, Found::Moved(r"C:\b".into())),
        look(r"C:\b", None, Found::Moved(r"C:\a".into())),
    ]);
    assert_eq!(on(&tags, r"C:\a"), [Tag::Blue]);
    assert_eq!(on(&tags, r"C:\b"), [Tag::Red]);
}

#[test]
fn a_look_that_is_out_of_date_changes_nothing() {
    let mut tags = tagged(&[(TAX, Tag::Red)]);
    tags.checked(&[look(TAX, None, Found::Here(Some("7".into())))]);
    let before = tags.clone();
    tags.checked(&[
        look(TAX, Some("6"), Found::Missing),
        look(r"C:\gone", None, Found::Moved(r"C:\x".into())),
    ]);
    assert_eq!(tags, before);
}

#[test]
fn a_missing_item_keeps_its_tags_but_isnt_counted() {
    let mut tags = tagged(&[(TAX, Tag::Red)]);
    tags.checked(&[look(TAX, None, Found::Missing)]);
    assert_eq!(tags.count(Tag::Red), 0);
    assert_eq!(on(&tags, TAX), [Tag::Red]);
    tags.checked(&[look(TAX, None, Found::Here(None))]);
    assert_eq!(tags.count(Tag::Red), 1);
}

#[test]
fn the_tagged_items_at_a_path_and_inside_it() {
    let tags = tagged(&[
        (r"C:\docs\a.txt", Tag::Red),
        (r"C:\docs\sub\b.txt", Tag::Red),
        (r"C:\docs 2\c.txt", Tag::Red),
        (r"C:\top.txt", Tag::Red),
    ]);
    let names = |folder| -> Vec<String> {
        let items = tags.at_or_inside(p(folder));
        items.into_iter().map(|item| item.path).collect()
    };
    assert_eq!(names(r"c:\Docs"), [r"C:\docs\a.txt", r"C:\docs\sub\b.txt"]);
    assert_eq!(names(r"C:\docs\A.TXT"), [r"C:\docs\a.txt"]);
    assert_eq!(names(r"C:\").len(), 4);
}

#[test]
fn the_file_reads_back_and_bad_items_are_dropped_alone() {
    let tags = tagged(&[(TAX, Tag::Red), (TAX, Tag::Purple)]);
    let json = serde_json::to_string(&tags).unwrap();
    assert!(json.contains(r#""tags":["red","purple"]"#), "{json}");
    assert_eq!(serde_json::from_str::<Tags>(&json).unwrap(), tags);

    let read: Tags = serde_json::from_str(
        r#"{"version":1,"later":true,"items":[
            {"path":"C:\\a","tags":["red","pink"]},
            {"path":"C:\\b","tags":[]},
            {"path":5},
            {"path":"","tags":["red"]}]}"#,
    )
    .unwrap();
    assert_eq!(read.items().count(), 1);
    assert_eq!(on(&read, r"C:\a"), [Tag::Red]);
    // A newer Shile's values survive.
    assert!(serde_json::to_string(&read).unwrap().contains("later"));
}
