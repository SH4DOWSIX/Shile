//! Tests for reading archives: real ones made here, and broken ones.

use std::io::Write as _;
use std::path::PathBuf;

use super::{Item, Packing, Problem, Stamp, What, list};

fn tar_bytes() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut add = |path: &str, kind: tar::EntryType, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        header.set_mtime(1_700_000_000);
        builder
            .append_data(&mut header, path, data)
            .expect("appended");
    };
    add("Photos/", tar::EntryType::Directory, b"");
    add("Photos/beach.jpg", tar::EntryType::Regular, &[7; 5000]);
    let long = format!("{}/x.txt", "deep".repeat(40));
    add(&long, tar::EntryType::Regular, b"hi");
    add("link", tar::EntryType::Symlink, b"");
    builder.into_inner().expect("finished")
}

fn on_disk(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("test");
    std::fs::write(&path, bytes).expect("written");
    (dir, path)
}

fn read(bytes: &[u8], packing: Packing) -> Result<Vec<Item>, Problem> {
    let (_dir, path) = on_disk(bytes);
    list(&path, packing, None, &mut || true)
}

#[test]
fn a_zip_is_listed() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let at = zip::DateTime::from_date_and_time(2026, 8, 11, 14, 30, 10).expect("a date");
    let options = zip::write::SimpleFileOptions::default().last_modified_time(at);
    zip.add_directory("Photos", options).expect("added");
    zip.start_file("Photos/beach.jpg", options).expect("added");
    zip.write_all(&[7; 5000]).expect("written");
    let bytes = zip.finish().expect("finished").into_inner();
    let items = read(&bytes, Packing::Zip).expect("listed");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].what, What::Folder);
    assert_eq!(items[1].path, "Photos/beach.jpg");
    assert_eq!((items[1].what, items[1].size), (What::File, 5000));
    assert!(matches!(
        items[1].modified,
        Some(Stamp::Clock {
            year: 2026,
            month: 8,
            hour: 14,
            ..
        })
    ));
}

#[test]
fn a_tar_is_listed_packed_or_not() {
    let plain = tar_bytes();
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(&plain).expect("packed");
    let packed = packed.finish().expect("finished");
    for (bytes, packing) in [(plain, Packing::Tar), (packed, Packing::TarGz)] {
        let items = read(&bytes, packing).expect("listed");
        let seen: Vec<_> = items.iter().map(|i| (i.what, i.size)).collect();
        assert_eq!(
            seen,
            [
                (What::Folder, 0),
                (What::File, 5000),
                (What::File, 2),
                (What::Other, 0)
            ]
        );
        assert_eq!(items[1].path, "Photos/beach.jpg");
        assert!(items[2].path.ends_with("deep/x.txt"));
    }
}

#[test]
fn a_broken_archive_says_so() {
    for packing in [
        Packing::Zip,
        Packing::SevenZip,
        Packing::Tar,
        Packing::TarGz,
    ] {
        let junk = read(&[0x5a; 4096], packing);
        assert!(
            matches!(junk, Err(Problem::Damaged)),
            "{packing:?}: {junk:?}"
        );
    }
    let missing = list(
        &PathBuf::from("no such file.zip"),
        Packing::Zip,
        None,
        &mut || true,
    );
    assert!(matches!(missing, Err(Problem::Io(_))));
}

#[test]
fn reading_stops_when_told() {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    let big = vec![0u8; 8 * 1024 * 1024];
    header.set_size(big.len() as u64);
    builder
        .append_data(&mut header, "big", big.as_slice())
        .expect("appended");
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed
        .write_all(&builder.into_inner().expect("finished"))
        .expect("packed");
    let (_dir, path) = on_disk(&packed.finish().expect("finished"));
    let stopped = list(&path, Packing::TarGz, None, &mut || false);
    assert!(matches!(stopped, Err(Problem::Stopped)), "{stopped:?}");
}

#[test]
fn a_7z_is_listed_and_a_locked_one_says_so() {
    let items = read(include_bytes!("test-plain.7z"), Packing::SevenZip).expect("listed");
    let mut seen: Vec<_> = items
        .iter()
        .map(|i| (i.path.as_str(), i.what, i.size))
        .collect();
    seen.sort_by_key(|(path, ..)| *path);
    assert_eq!(
        seen,
        [
            ("plain.txt", What::File, 5),
            ("real folder.zip", What::Folder, 0),
            ("real folder.zip/x.txt", What::File, 1),
        ]
    );
    assert!(items.iter().all(|i| i.modified.is_some()));
    let locked = read(include_bytes!("test-locked.7z"), Packing::SevenZip);
    assert!(matches!(locked, Err(Problem::Locked)), "{locked:?}");
}
