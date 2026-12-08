use std::sync::atomic::AtomicBool;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::entry::{Attributes, Entry};
use crate::fake::FakeFs;
use crate::search::index::build::{BuildJob, build};

fn no_prep() {}

fn sample_index() -> NameIndex {
    let fs = FakeFs::new();
    let mut photo = Entry::file("Café photo.jpg", 123_456_789_012);
    photo.modified = Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    photo.attributes = Attributes {
        hidden: true,
        ..Attributes::default()
    };
    fs.add_entry(r"D:\pictures\2026", photo)
        .add_file(r"D:\pictures\notes.txt", 5)
        .add_file(r"D:\docs\notes.txt", 6)
        .add_dir(r"D:\日本語");
    let job = BuildJob {
        root: r"D:\".into(),
        volume: 77,
        threads: 2,
        prepare_thread: &no_prep,
        now: UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    };
    build(&job, &fs, &AtomicBool::new(false), &mut |_| {}).expect("built")
}

#[test]
fn an_index_comes_back_exactly_as_saved() {
    let index = sample_index();
    let back = decode(&encode(&index)).expect("loaded");
    assert_eq!(back, index);
    assert_eq!(back.volume(), 77);
    assert_eq!(back.root(), Path::new(r"D:\"));
}

#[test]
fn an_empty_index_round_trips() {
    let index = NameIndex {
        root: r"E:\".into(),
        ..NameIndex::default()
    };
    let back = decode(&encode(&index)).expect("loaded");
    assert!(back.is_empty());
    assert_eq!(back.root(), Path::new(r"E:\"));
}

#[test]
fn saving_and_loading_a_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = file_for(&dir.path().join("index"), 'd');
    assert!(path.ends_with(r"index\D.index"));
    assert!(matches!(load(&path), Err(LoadError::Missing)));
    let index = sample_index();
    let saved = save(&index, &path).expect("saved");
    let (back, fingerprint) = load(&path).expect("loaded");
    assert_eq!(back, index);
    assert_eq!(fingerprint, saved.fingerprint);
    assert_eq!(saved.bytes, encode(&index).len() as u64);
    // Saving again replaces it, leaving no temporary file behind.
    save(&NameIndex::default(), &path).expect("saved again");
    let (back, other) = load(&path).expect("loaded");
    assert!(back.is_empty());
    assert_ne!(other, fingerprint);
    let left: Vec<_> = std::fs::read_dir(path.parent().expect("folder"))
        .expect("listed")
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, ["D.index"]);
}

#[test]
fn a_file_that_is_not_an_index_is_refused() {
    assert!(matches!(decode(b""), Err(LoadError::Damaged(_))));
    assert!(matches!(
        decode(b"{\"theme\":\"dark\"}"),
        Err(LoadError::Damaged(_))
    ));
}

#[test]
fn another_version_is_refused() {
    let mut bytes = encode(&sample_index());
    bytes[8] = 99;
    assert!(matches!(decode(&bytes), Err(LoadError::OtherVersion)));
}

#[test]
fn a_cut_short_or_padded_file_is_refused() {
    let bytes = encode(&sample_index());
    for len in [10, 40, bytes.len() / 2, bytes.len() - 1] {
        assert!(
            matches!(decode(&bytes[..len]), Err(LoadError::Damaged(_))),
            "cut to {len}"
        );
    }
    let mut padded = bytes;
    padded.push(0);
    assert!(matches!(decode(&padded), Err(LoadError::Damaged(_))));
}

#[test]
fn no_damaged_byte_can_crash_loading() {
    // Flip every byte in turn: each must load (it hit a size or date) or be refused, never panic,
    // and anything that loads must still give a path for every item.
    let bytes = encode(&sample_index());
    for at in 0..bytes.len() {
        for flip in [0x01, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[at] ^= flip;
            if let Ok(index) = decode(&damaged) {
                for id in 0..index.len() as u32 {
                    let _ = index.path_of(id);
                }
            }
        }
    }
}

/// The byte where the item lists start (after the header, root and names).
fn items_start(index: &NameIndex) -> usize {
    8 + 4 * 2
        + 8 * 2
        + 4
        + index.root().to_string_lossy().len()
        + 4 * 3
        + index.names().text().len()
        + 4 * (index.names().len() + 1)
}

#[test]
fn an_item_whose_folder_comes_after_it_is_refused() {
    let index = sample_index();
    let mut bytes = encode(&index);
    // Point the first item's folder at the last item.
    let at = items_start(&index);
    let last = (index.len() as u32 - 1).to_le_bytes();
    bytes[at..at + 4].copy_from_slice(&last);
    assert!(matches!(decode(&bytes), Err(LoadError::Damaged(_))));
}

#[test]
fn an_unknown_name_or_flag_is_refused() {
    let index = sample_index();
    let names_at = items_start(&index) + 4 * index.len();
    let mut bytes = encode(&index);
    bytes[names_at..names_at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(decode(&bytes), Err(LoadError::Damaged(_))));
    let flags_at = names_at + 4 * index.len();
    let mut bytes = encode(&index);
    bytes[flags_at] = 0x80;
    assert!(matches!(decode(&bytes), Err(LoadError::Damaged(_))));
}
