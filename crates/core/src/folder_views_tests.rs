use super::*;
use crate::columns::ColumnId;
use crate::grouping::GroupBy;
use crate::sort::SortKey;
use crate::view_layout::{IconSize, Layout};

fn location(path: &str) -> Location {
    match Location::parse_with(path, None, &|_| None) {
        Ok(location) => location,
        Err(e) => panic!("{path}: {e:?}"),
    }
}

const BY_NAME: SortOrder = SortOrder::new(SortKey::Name, false);
const NEWEST_FIRST: SortOrder = SortOrder::new(SortKey::Modified, true);

fn wide_size() -> ColumnLayout {
    // Name | Modified | Type | Size: dragging the Type|Size edge left widens Size by 50.
    ColumnLayout::default().resized(2, -50., 2000.)
}

#[test]
fn folders_without_their_own_view_use_the_defaults() {
    let views = FolderViews::default();
    let photos = location(r"D:\Photos");
    assert_eq!(views.sort_for(&photos, NEWEST_FIRST), NEWEST_FIRST);
    let default = wide_size();
    assert_eq!(views.columns_for(&photos, &default), &default);
    assert!(views.is_empty());
}

#[test]
fn a_folder_keeps_its_own_sort_and_columns_apart() {
    let mut views = FolderViews::default();
    let photos = location(r"D:\Photos");
    views.set_sort(&photos, NEWEST_FIRST, BY_NAME);
    assert_eq!(views.sort_for(&photos, BY_NAME), NEWEST_FIRST);
    // Its columns still follow the default, whatever that becomes.
    let default = wide_size();
    assert_eq!(views.columns_for(&photos, &default), &default);

    views.set_columns(&photos, wide_size(), &ColumnLayout::default());
    let fresh = ColumnLayout::default();
    assert_eq!(views.columns_for(&photos, &fresh), &wide_size());
    // Other folders aren't touched.
    let other = location(r"D:\Music");
    assert_eq!(views.sort_for(&other, BY_NAME), BY_NAME);
    assert_eq!(views.columns_for(&other, &fresh), &fresh);
    assert_eq!(views.len(), 1);
}

#[test]
fn folders_match_whatever_the_letter_case() {
    let mut views = FolderViews::default();
    views.set_sort(&location(r"D:\Photos\2024"), NEWEST_FIRST, BY_NAME);
    assert_eq!(
        views.sort_for(&location(r"d:\PHOTOS\2024"), BY_NAME),
        NEWEST_FIRST
    );
    views.set_sort(&location(r"d:\photos\2024"), BY_NAME, BY_NAME);
    assert!(views.is_empty(), "same folder, back to the default");
}

#[test]
fn choosing_the_default_again_forgets_that_part() {
    let mut views = FolderViews::default();
    let photos = location(r"D:\Photos");
    views.set_sort(&photos, NEWEST_FIRST, BY_NAME);
    views.set_columns(&photos, wide_size(), &ColumnLayout::default());
    views.set_sort(&photos, BY_NAME, BY_NAME);
    assert_eq!(
        views.get(&photos),
        Some(&FolderView {
            sort: None,
            columns: Some(wide_size()),
            ..FolderView::default()
        })
    );
    views.set_columns(&photos, ColumnLayout::default(), &ColumnLayout::default());
    assert_eq!(views.get(&photos), None, "nothing of its own left");
    assert!(views.is_empty());
}

#[test]
fn forgetting_one_folder_or_all() {
    let mut views = FolderViews::default();
    let (photos, music) = (location(r"D:\Photos"), location(r"D:\Music"));
    views.set_sort(&photos, NEWEST_FIRST, BY_NAME);
    views.set_sort(&music, NEWEST_FIRST, BY_NAME);
    views.forget(&location(r"d:\photos"));
    assert_eq!(views.sort_for(&photos, BY_NAME), BY_NAME);
    assert_eq!(views.sort_for(&music, BY_NAME), NEWEST_FIRST);
    views.clear();
    assert!(views.is_empty());
}

#[test]
fn the_folder_changed_longest_ago_is_dropped_first() {
    let mut views = FolderViews::default();
    for i in 0..MAX_FOLDERS {
        views.set_sort(&location(&format!(r"D:\f{i}")), NEWEST_FIRST, BY_NAME);
    }
    // Touching f0 again makes it the newest, so f1 is the oldest now.
    views.set_columns(&location(r"D:\f0"), wide_size(), &ColumnLayout::default());
    views.set_sort(&location(r"D:\extra"), NEWEST_FIRST, BY_NAME);
    assert_eq!(views.len(), MAX_FOLDERS);
    assert!(views.get(&location(r"D:\f0")).is_some());
    assert!(views.get(&location(r"D:\f1")).is_none());
    assert!(views.get(&location(r"D:\extra")).is_some());
}

#[test]
fn network_folders_are_remembered_too() {
    let mut views = FolderViews::default();
    let share = location(r"\\nas\media\Films");
    views.set_sort(&share, NEWEST_FIRST, BY_NAME);
    assert_eq!(
        views.sort_for(&location(r"\\NAS\Media\films"), BY_NAME),
        NEWEST_FIRST
    );
}

#[test]
fn saves_and_reads_back() {
    let mut views = FolderViews::default();
    views.set_sort(&location(r"D:\Photos"), NEWEST_FIRST, BY_NAME);
    views.set_columns(
        &location(r"D:\Music"),
        wide_size(),
        &ColumnLayout::default(),
    );
    let json = serde_json::to_string(&views).unwrap_or_default();
    assert!(
        json.contains(r#"{"folder":"D:\\Photos","sort":{"key":"modified","descending":true}}"#),
        "{json}"
    );
    assert!(json.contains(r#""version":1"#), "{json}");
    let back: FolderViews = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(back, views);
    // The newest change stays first.
    assert_eq!(back.folders[0].folder, r"D:\Music");
}

#[test]
fn reading_is_forgiving() {
    let views: FolderViews = serde_json::from_str(
        r#"{"version":"x","folders":[
            {"folder":"D:\\Photos","sort":{"key":"colour"},"columns":[{"id":"size","width":90}]},
            {"sort":{"key":"size","descending":true}},
            7,
            {"folder":"d:\\photos","sort":{"key":"size"}},
            {"folder":"D:\\Empty"},
            {"folder":"D:\\Music","sort":{"key":"type"}}
        ],"from_the_future":true}"#,
    )
    .unwrap_or_default();
    let photos = location(r"D:\Photos");
    let own = views.get(&photos).cloned().unwrap_or_default();
    assert_eq!(own.sort, None, "a bad sort follows the default");
    assert_eq!(
        own.columns.map(|c| c.columns()[0].id),
        Some(ColumnId::Size),
        "its columns are kept"
    );
    assert_eq!(
        views.sort_for(&location(r"D:\Music"), BY_NAME).key,
        SortKey::Type
    );
    assert_eq!(
        views.len(),
        2,
        "no folder, a repeat and an empty one dropped"
    );
    assert_eq!(views.version, VERSION);
    let json = serde_json::to_string(&views).unwrap_or_default();
    assert!(json.contains(r#""from_the_future":true"#), "{json}");

    let junk: FolderViews = serde_json::from_str(r#"{"folders":"lots"}"#).unwrap_or_default();
    assert!(junk.is_empty());
}

#[test]
fn a_folder_keeps_its_own_layout_and_picture_size() {
    let mut views = FolderViews::default();
    let photos = location(r"D:\Photos");
    let (details, medium) = (Layout::Details, IconSize::DEFAULT);
    assert_eq!(views.layout_for(&photos, details), details);
    assert_eq!(views.icon_size_for(&photos, medium), medium);

    views.set_layout(&photos, Layout::Icons, details);
    views.set_icon_size(&photos, IconSize::new(200), medium);
    assert_eq!(views.layout_for(&photos, details), Layout::Icons);
    assert_eq!(views.icon_size_for(&photos, medium), IconSize::new(200));
    // Its sort still follows the default.
    assert_eq!(views.sort_for(&photos, NEWEST_FIRST), NEWEST_FIRST);
    // Other folders aren't touched.
    assert_eq!(views.layout_for(&location(r"D:\Music"), details), details);

    // Saved and read back.
    let json = serde_json::to_string(&views).unwrap_or_default();
    assert!(
        json.contains(r#""layout":"icons","icon_size":200"#),
        "{json}"
    );
    let back: FolderViews = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(back, views);

    // Back to the defaults: nothing of its own left.
    views.set_layout(&photos, details, details);
    views.set_icon_size(&photos, medium, medium);
    assert!(views.is_empty());
}

#[test]
fn an_unreadable_layout_or_size_follows_the_default() {
    let views: FolderViews = serde_json::from_str(
        r#"{"folders":[{"folder":"D:\\Photos","layout":"tiles","icon_size":"big","sort":{"key":"size"}}]}"#,
    )
    .unwrap_or_default();
    let own = views
        .get(&location(r"D:\Photos"))
        .cloned()
        .unwrap_or_default();
    assert_eq!(own.layout, None);
    assert_eq!(own.icon_size, None);
    assert_eq!(
        own.sort.map(|s| s.key),
        Some(SortKey::Size),
        "the rest is kept"
    );
}

#[test]
fn a_folder_keeps_its_own_grouping() {
    let mut views = FolderViews::default();
    let photos = location(r"D:\Photos");
    assert_eq!(views.group_for(&photos, GroupBy::None), GroupBy::None);
    views.set_group(&photos, GroupBy::Modified, GroupBy::None);
    assert_eq!(views.group_for(&photos, GroupBy::None), GroupBy::Modified);
    assert_eq!(
        views.group_for(&location(r"D:\Music"), GroupBy::Size),
        GroupBy::Size
    );
    let json = serde_json::to_string(&views).unwrap_or_default();
    assert!(json.contains(r#""group":"modified""#), "{json}");
    let back: FolderViews = serde_json::from_str(&json).unwrap_or_default();
    assert_eq!(back, views);
    // An unreadable grouping follows the default; choosing the default forgets it.
    let odd: FolderViews = serde_json::from_str(
        r#"{"folders":[{"folder":"D:\Photos","group":"colour","layout":"icons"}]}"#,
    )
    .unwrap_or_default();
    assert_eq!(odd.group_for(&photos, GroupBy::Type), GroupBy::Type);
    views.set_group(&photos, GroupBy::None, GroupBy::None);
    assert!(views.is_empty());
}

#[test]
fn leaving_the_column_view_forgets_it_in_every_folder() {
    let mut views = FolderViews::default();
    let (a, b, c) = (location(r"D:\A"), location(r"D:\B"), location(r"D:\C"));
    views.set_layout(&a, Layout::Columns, Layout::Details);
    views.set_layout(&b, Layout::Columns, Layout::Details);
    views.set_sort(&b, NEWEST_FIRST, BY_NAME);
    views.set_layout(&c, Layout::Icons, Layout::Details);
    views.forget_layout(Layout::Columns);
    assert_eq!(views.layout_for(&a, Layout::Details), Layout::Details);
    assert_eq!(views.layout_for(&b, Layout::Details), Layout::Details);
    // The rest of each folder's view stays; a folder left with nothing is dropped.
    assert_eq!(views.sort_for(&b, BY_NAME), NEWEST_FIRST);
    assert_eq!(views.layout_for(&c, Layout::Details), Layout::Icons);
    assert_eq!(views.len(), 2);
}
