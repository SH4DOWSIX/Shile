//! Tests for looking into archives, on the real disk (in temporary folders).

use shile_core::archive::Kind;

use super::*;

/// Holds one file, "in/a.txt" ("hello").
const ZIP: &[u8] = include_bytes!("test.zip");
/// Its list can't be read without the password, "secret".
const LIST_LOCKED: &[u8] = include_bytes!("../../../formats/src/archive/samples/list-locked.7z");
/// Its list can, its files can't.
const FILES_LOCKED: &[u8] = include_bytes!("../../../formats/src/archive/samples/aes.zip");

fn archive(name: &str, kind: Kind, bytes: &[u8]) -> (tempfile::TempDir, Inside) {
    let dir = tempfile::tempdir().expect("temp dir");
    let archive = dir.path().join(name);
    std::fs::write(&archive, bytes).expect("written");
    let at = Inside {
        archive,
        kind,
        inner: PathBuf::new(),
    };
    (dir, at)
}

fn inside(at: &Inside, inner: &str) -> Inside {
    Inside {
        inner: inner.into(),
        ..at.clone()
    }
}

#[test]
fn an_archive_lists_at_a_glance_without_being_remembered() {
    let (_dir, at) = archive("glance.zip", Kind::Zip, ZIP);
    let outline = contents(&at).expect("listed");
    assert_eq!((outline.folders, outline.files, outline.bytes), (1, 1, 5));
    assert_eq!(outline.lines[1].entry.name, "a.txt");
    assert_eq!(super::super::facts(&at.archive), None);
}

#[test]
fn the_start_of_a_packed_file_is_read_in_memory() {
    let (dir, at) = archive("start.zip", Kind::Zip, ZIP);
    let file = inside(&at, r"in\a.txt");
    assert_eq!(read_start(&file, 100), Ok((b"hello".to_vec(), true)));
    assert_eq!(read_start(&file, 5), Ok((b"hello".to_vec(), true)));
    assert_eq!(read_start(&file, 2), Ok((b"he".to_vec(), false)));
    let missing = read_start(&inside(&at, r"in\b.txt"), 5);
    assert_eq!(missing, Err(Hidden::Failed(FsError::NotFound)));
    // Nothing was written anywhere near it.
    assert_eq!(std::fs::read_dir(dir.path()).expect("listed").count(), 1);
}

#[test]
fn it_gives_up_when_time_is_up() {
    let (_dir, at) = archive("late.zip", Kind::Zip, ZIP);
    let now = Instant::now();
    assert_eq!(contents_until(&at, now), Err(Hidden::TooLong));
    contents(&at).expect("listed in time");
    browse::open(&at, &mut || true).expect("remembered");
    let late = read_start_until(&inside(&at, r"in\a.txt"), 100, now);
    assert_eq!(late, Err(Hidden::TooLong));
}

#[test]
fn locked_ones_say_so_until_the_password_is_typed() {
    let (_dir, at) = archive("list.7z", Kind::SevenZip, LIST_LOCKED);
    assert_eq!(contents(&at), Err(Hidden::Locked));
    password::keep(&at.archive, "wrong".to_owned());
    assert_eq!(contents(&at), Err(Hidden::Locked));
    password::keep(&at.archive, "secret".to_owned());
    assert!(contents(&at).expect("unlocked").files > 0);

    let (_dir, at) = archive("files.zip", Kind::Zip, FILES_LOCKED);
    let listed = browse::open(&at, &mut || true).expect("listed");
    let listed = listed.expect("not stopped");
    let file = listed
        .tree
        .placed()
        .iter()
        .flatten()
        .find(|p| !p.folder && p.size > 0)
        .expect("a file");
    let file = Inside {
        inner: file.path.clone(),
        ..at.clone()
    };
    assert_eq!(read_start(&file, 10), Err(Hidden::Locked));
    password::keep(&at.archive, "secret".to_owned());
    assert!(read_start(&file, 10).is_ok());
}

#[test]
fn a_damaged_one_says_why() {
    let (_dir, at) = archive("broken.zip", Kind::Zip, b"not a zip at all");
    assert!(matches!(
        contents(&at),
        Err(Hidden::Failed(FsError::Other(_)))
    ));
}
