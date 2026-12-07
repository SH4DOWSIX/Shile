use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;
use crate::entry::Entry;
use crate::filter::NameFilter;

/// 2024-01-02 03:04:05 UTC as Windows ticks.
const TICKS: u64 = 116_444_736_000_000_000 + 1_704_164_645 * 10_000_000;

fn when() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_704_164_645)
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn version_2(path: &str, size: u64, ticks: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(2u64.to_le_bytes());
    bytes.extend(size.to_le_bytes());
    bytes.extend(ticks.to_le_bytes());
    let chars = u32::try_from(path.encode_utf16().count() + 1).expect("short");
    bytes.extend(chars.to_le_bytes());
    bytes.extend(wide(path));
    bytes.extend([0, 0]);
    bytes
}

fn version_1(path: &str, size: u64, ticks: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(1u64.to_le_bytes());
    bytes.extend(size.to_le_bytes());
    bytes.extend(ticks.to_le_bytes());
    let mut name = wide(path);
    name.resize(520, 0);
    bytes.extend(name);
    bytes
}

#[test]
fn reads_a_windows_10_record() {
    let record =
        parse_record(&version_2(r"C:\Users\me\Desktop\report.pdf", 4_300, TICKS)).expect("parsed");
    assert_eq!(
        record.original,
        OsString::from(r"C:\Users\me\Desktop\report.pdf")
    );
    assert_eq!(record.size, 4_300);
    assert_eq!(record.deleted, Some(when()));
}

#[test]
fn reads_an_older_windows_record() {
    let record = parse_record(&version_1(r"D:\old\notes.txt", 12, TICKS)).expect("parsed");
    assert_eq!(record.original, OsString::from(r"D:\old\notes.txt"));
    assert_eq!(record.size, 12);
    assert_eq!(record.deleted, Some(when()));
}

#[test]
fn refuses_records_cut_short_or_unknown() {
    let full = version_2(r"C:\a.txt", 1, TICKS);
    assert!(
        parse_record(&full[..full.len() - 4]).is_none(),
        "path cut short"
    );
    assert!(parse_record(&full[..20]).is_none(), "header cut short");
    assert!(parse_record(&[]).is_none());
    let mut odd = full.clone();
    odd[0] = 3;
    assert!(parse_record(&odd).is_none(), "unknown version");
    assert!(parse_record(&version_2("", 1, TICKS)).is_none(), "no path");
    assert!(parse_record(&version_1(r"C:\a", 1, TICKS)[..100]).is_none());
}

#[test]
fn a_missing_date_is_none() {
    let record = parse_record(&version_2(r"C:\a.txt", 1, 0)).expect("parsed");
    assert_eq!(record.deleted, None);
}

#[test]
fn a_huge_length_is_refused_not_trusted() {
    let mut bytes = version_2(r"C:\a.txt", 1, TICKS);
    bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(parse_record(&bytes).is_none());
}

#[cfg(windows)]
#[test]
fn keeps_names_that_are_not_valid_unicode() {
    use std::os::windows::ffi::OsStringExt;
    let mut bytes = version_2(r"C:\x", 1, TICKS);
    // Replace "x" with a lone surrogate.
    let at = 28 + 3 * 2;
    bytes[at..at + 2].copy_from_slice(&0xD800u16.to_le_bytes());
    let record = parse_record(&bytes).expect("parsed");
    let expected =
        OsString::from_wide(&[u16::from(b'C'), u16::from(b':'), u16::from(b'\\'), 0xD800]);
    assert_eq!(record.original, expected);
}

#[test]
fn records_are_found_only_beside_items_stored_in_a_bin() {
    assert_eq!(
        record_of(Path::new(r"D:\$Recycle.Bin\S-1-5-21-1\$RAB12CD.txt")),
        Some(PathBuf::from(r"D:\$Recycle.Bin\S-1-5-21-1\$IAB12CD.txt"))
    );
    assert_eq!(
        record_of(Path::new(r"C:\$RECYCLE.BIN\S-1-5-21-1\$RAB12CD")),
        Some(PathBuf::from(r"C:\$RECYCLE.BIN\S-1-5-21-1\$IAB12CD"))
    );
    // Something inside a recycled folder, or outside any Bin, or not a stored name: never.
    assert_eq!(
        record_of(Path::new(
            r"C:\$Recycle.Bin\S-1-5-21-1\$RAB12CD\$Rinner.txt"
        )),
        None
    );
    assert_eq!(record_of(Path::new(r"C:\work\S-1\$RAB12CD.txt")), None);
    assert_eq!(record_of(Path::new(r"C:\$Recycle.Bin\S-1\$R")), None);
    assert_eq!(
        record_of(Path::new(r"C:\$Recycle.Bin\S-1\desktop.ini")),
        None
    );
    assert_eq!(record_of(Path::new("bin:3")), None);
}

#[test]
fn stored_names_follow_record_names() {
    assert_eq!(
        stored_name(OsStr::new("$IAB12CD.txt")),
        Some(OsString::from("$RAB12CD.txt"))
    );
    assert_eq!(
        stored_name(OsStr::new("$IAB12CD")),
        Some(OsString::from("$RAB12CD"))
    );
    assert_eq!(stored_name(OsStr::new("$RAB12CD.txt")), None);
    assert_eq!(stored_name(OsStr::new("$I")), None);
    assert_eq!(stored_name(OsStr::new("desktop.ini")), None);
}

fn item(original: &str, size: u64, deleted_secs: u64, stored: &str) -> Recycled {
    let record = Record {
        original: original.into(),
        size,
        deleted: Some(UNIX_EPOCH + Duration::from_secs(deleted_secs)),
    };
    let stored_entry = if original.ends_with('\\') || !original.contains('.') {
        Entry::dir(stored)
    } else {
        Entry::file(stored, 0)
    };
    Recycled::new(record, PathBuf::from(stored), stored_entry).expect("valid")
}

#[test]
fn an_item_shows_its_original_name_folder_and_size() {
    let it = item(
        r"C:\Users\me\report.pdf",
        4_300,
        10,
        r"C:\$Recycle.Bin\S-1\$R1.pdf",
    );
    assert_eq!(it.entry.name, "report.pdf");
    assert_eq!(it.entry.size, 4_300);
    assert_eq!(it.original_folder, PathBuf::from(r"C:\Users\me"));
    assert_eq!(it.original_text(), r"C:\Users\me");
    assert_eq!(it.original_path(), PathBuf::from(r"C:\Users\me\report.pdf"));
    assert_eq!(it.stored, PathBuf::from(r"C:\$Recycle.Bin\S-1\$R1.pdf"));
    // A folder keeps its total size from the record.
    let folder = item(r"D:\Photos", 9_000, 10, r"D:\$Recycle.Bin\S-1\$R2");
    assert!(folder.entry.is_dir());
    assert_eq!(folder.entry.size, 9_000);
}

#[test]
fn a_record_without_a_name_makes_no_item() {
    let record = Record {
        original: r"C:\".into(),
        size: 0,
        deleted: None,
    };
    assert!(Recycled::new(record, PathBuf::from("x"), Entry::dir("x")).is_none());
}

fn names(items: &[Recycled]) -> Vec<String> {
    items.iter().map(|i| i.entry.name.clone()).collect()
}

fn sample() -> Vec<Recycled> {
    vec![
        item(r"C:\b\zeta.txt", 300, 30, r"C:\$Recycle.Bin\S\$R1.txt"),
        item(r"C:\a\alpha.pdf", 100, 10, r"C:\$Recycle.Bin\S\$R2.pdf"),
        item(r"D:\c\Photos", 900, 20, r"D:\$Recycle.Bin\S\$R3"),
        item(r"C:\c\mid.doc", 200, 20, r"C:\$Recycle.Bin\S\$R4.doc"),
    ]
}

#[test]
fn starts_with_the_most_recently_deleted_first_folders_on_top() {
    let mut items = sample();
    BinOrder::default().sort(&mut items);
    assert_eq!(
        names(&items),
        ["Photos", "zeta.txt", "mid.doc", "alpha.pdf"]
    );
}

#[test]
fn sorts_by_each_column() {
    let mut items = sample();
    let by = |key, descending| BinOrder { key, descending };
    by(BinColumn::Name, false).sort(&mut items);
    assert_eq!(
        names(&items),
        ["Photos", "alpha.pdf", "mid.doc", "zeta.txt"]
    );
    by(BinColumn::OriginalLocation, false).sort(&mut items);
    assert_eq!(
        names(&items),
        ["Photos", "alpha.pdf", "zeta.txt", "mid.doc"]
    );
    by(BinColumn::Size, true).sort(&mut items);
    assert_eq!(
        names(&items),
        ["Photos", "zeta.txt", "mid.doc", "alpha.pdf"]
    );
    by(BinColumn::Type, false).sort(&mut items);
    assert_eq!(
        names(&items),
        ["Photos", "mid.doc", "alpha.pdf", "zeta.txt"]
    );
}

#[test]
fn items_sharing_a_name_keep_a_steady_order() {
    let mut items = vec![
        item(r"C:\b\same.txt", 1, 5, r"C:\$Recycle.Bin\S\$R9.txt"),
        item(r"C:\a\same.txt", 1, 5, r"C:\$Recycle.Bin\S\$R1.txt"),
    ];
    BinOrder::default().sort(&mut items);
    let stored: Vec<&Path> = items.iter().map(|i| i.stored.as_path()).collect();
    assert_eq!(
        stored,
        [
            Path::new(r"C:\$Recycle.Bin\S\$R1.txt"),
            Path::new(r"C:\$Recycle.Bin\S\$R9.txt")
        ]
    );
}

#[test]
fn clicking_a_heading_flips_or_starts_in_its_usual_direction() {
    let order = BinOrder::default();
    assert_eq!(
        order.clicked(BinColumn::Deleted),
        BinOrder {
            key: BinColumn::Deleted,
            descending: false
        }
    );
    assert_eq!(
        order.clicked(BinColumn::Name),
        BinOrder {
            key: BinColumn::Name,
            descending: false
        }
    );
    assert!(order.clicked(BinColumn::Size).descending);
}

#[test]
fn the_filter_matches_names_and_where_they_came_from() {
    let items = sample();
    let by_name = NameFilter::new("zeta").expect("query");
    assert_eq!(names(&filtered(&items, &by_name)), ["zeta.txt"]);
    let by_place = NameFilter::new(r"D:\c").expect("query");
    assert_eq!(names(&filtered(&items, &by_place)), ["Photos"]);
    assert_eq!(total_size(&items), 1_500);
}

#[test]
fn a_menu_choice_keeps_or_starts_a_columns_direction() {
    let order = BinOrder {
        key: BinColumn::Name,
        descending: true,
    };
    // The column already sorted by keeps its way round.
    assert_eq!(order.chosen(BinColumn::Name), order);
    // Another starts the way its heading does.
    assert_eq!(
        order.chosen(BinColumn::Size),
        BinOrder {
            key: BinColumn::Size,
            descending: true
        }
    );
    assert_eq!(
        order.chosen(BinColumn::Type),
        BinOrder {
            key: BinColumn::Type,
            descending: false
        }
    );
    assert!(!order.with_descending(false).descending);
    assert_eq!(order.with_descending(false).key, BinColumn::Name);
}

#[test]
fn an_item_can_be_sent_to_another_folder_keeping_its_name() {
    let moved = item(r"C:\work\report.pdf", 10, 5, r"C:\$Recycle.Bin\S\$R1.pdf")
        .going_to(Path::new(r"D:\inbox"));
    assert_eq!(moved.original_path(), PathBuf::from(r"D:\inbox\report.pdf"));
    assert_eq!(moved.stored, PathBuf::from(r"C:\$Recycle.Bin\S\$R1.pdf"));
}

#[test]
fn only_items_stored_in_a_bin_are_taken_for_them() {
    assert!(is_stored_item(Path::new(
        r"D:\$Recycle.Bin\S-1-5-21-1\$RAB12CD.txt"
    )));
    assert!(!is_stored_item(Path::new(
        r"D:\$Recycle.Bin\S-1-5-21-1\$IAB12CD.txt"
    )));
    assert!(!is_stored_item(Path::new(r"D:\work\$RAB12CD.txt")));
}
