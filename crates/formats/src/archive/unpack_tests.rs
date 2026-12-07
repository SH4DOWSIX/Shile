//! Tests for unpacking, on small archives made by 7-Zip (`samples`, password "secret"), each
//! holding `in/a.txt` ("hello"), `in/empty.txt` and `in/deep/b.txt` (3,000 bytes).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use super::{Enough, Packing, Problem, Receiver, list, unpack};

/// Keeps what it's handed.
#[derive(Default)]
struct Keeper {
    only: Option<usize>,
    open: Option<(usize, Vec<u8>)>,
    kept: BTreeMap<usize, Vec<u8>>,
    /// Stop after this many bytes.
    most: Option<usize>,
}

impl Receiver for Keeper {
    fn wants(&self, index: usize) -> bool {
        self.only.is_none_or(|only| only == index)
    }
    fn start(&mut self, index: usize) -> Result<(), Enough> {
        assert!(self.open.is_none(), "one at a time");
        self.open = Some((index, Vec::new()));
        Ok(())
    }
    fn piece(&mut self, bytes: &[u8]) -> Result<(), Enough> {
        let (_, held) = self.open.as_mut().expect("started");
        held.extend(bytes);
        match self.most {
            Some(most) if held.len() > most => Err(Enough),
            _ => Ok(()),
        }
    }
    fn finish(&mut self) -> Result<(), Enough> {
        let (index, held) = self.open.take().expect("started");
        assert!(self.kept.insert(index, held).is_none(), "once each");
        Ok(())
    }
    fn stopped(&self) -> bool {
        false
    }
}

fn sample(name: &str) -> (PathBuf, Packing) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/archive/samples")
        .join(name);
    let packing = if name.ends_with(".7z") {
        Packing::SevenZip
    } else {
        Packing::Zip
    };
    (path, packing)
}

/// The files of the sample `name`, by name.
fn contents(name: &str, password: Option<&str>) -> Result<BTreeMap<String, Vec<u8>>, Problem> {
    let (path, packing) = sample(name);
    let items = list(&path, packing, password, &mut || true)?;
    let mut keeper = Keeper::default();
    unpack(&path, packing, password, &mut keeper)?;
    Ok(keeper
        .kept
        .into_iter()
        .map(|(i, bytes)| {
            assert_eq!(items[i].size, bytes.len() as u64);
            let name = items[i].path.replace('\\', "/");
            (name, bytes)
        })
        .collect())
}

fn expected() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([
        ("in/a.txt".to_owned(), b"hello".to_vec()),
        ("in/empty.txt".to_owned(), Vec::new()),
        (
            "in/deep/b.txt".to_owned(),
            "again and ".repeat(300).into_bytes(),
        ),
    ])
}

#[test]
fn every_packing_gives_back_the_files() {
    for name in ["solid.7z", "loose.7z", "d64.zip", "bz.zip"] {
        assert_eq!(contents(name, None).expect(name), expected(), "{name}");
    }
}

#[test]
fn locked_archives_open_with_their_password_only() {
    for name in ["contents-locked.7z", "aes.zip", "old-lock.zip"] {
        let none = contents(name, None);
        assert!(
            matches!(none, Err(Problem::NeedsPassword)),
            "{name}: {none:?}"
        );
        let wrong = contents(name, Some("guess"));
        assert!(
            matches!(wrong, Err(Problem::WrongPassword)),
            "{name}: {wrong:?}"
        );
        assert_eq!(contents(name, Some("secret")).expect(name), expected());
    }
    // Even its list is locked.
    for password in [None, Some("guess")] {
        let locked = contents("list-locked.7z", password);
        assert!(matches!(locked, Err(Problem::Locked)), "{locked:?}");
    }
    let open = contents("list-locked.7z", Some("secret")).expect("opened");
    assert_eq!(open, expected());
}

#[test]
fn one_file_can_be_had_alone() {
    for name in ["solid.7z", "loose.7z", "d64.zip"] {
        let (path, packing) = sample(name);
        let items = list(&path, packing, None, &mut || true).expect("listed");
        for (i, item) in items.iter().enumerate() {
            let mut keeper = Keeper {
                only: Some(i),
                ..Keeper::default()
            };
            unpack(&path, packing, None, &mut keeper).expect(name);
            let wanted = expected().remove(&item.path.replace('\\', "/"));
            assert_eq!(keeper.kept.remove(&i), wanted, "{name}: {}", item.path);
            assert!(keeper.kept.is_empty());
        }
    }
}

#[test]
fn tars_unpack_and_links_are_left_out() {
    let mut builder = tar::Builder::new(Vec::new());
    let mut add = |path: &str, kind: tar::EntryType, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(data.len() as u64);
        builder
            .append_data(&mut header, path, data)
            .expect("appended");
    };
    add("d/", tar::EntryType::Directory, b"");
    add("link", tar::EntryType::Symlink, b"");
    add("d/a.txt", tar::EntryType::Regular, b"hello");
    let plain = builder.into_inner().expect("finished");
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(&plain).expect("packed");
    let packed = packed.finish().expect("finished");
    let cut = packed[..packed.len() / 2].to_vec();
    let go = |bytes: &[u8], packing| {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("t");
        std::fs::write(&path, bytes).expect("written");
        let mut keeper = Keeper::default();
        unpack(&path, packing, None, &mut keeper).map(|()| keeper.kept)
    };
    let wanted = BTreeMap::from([(2, b"hello".to_vec())]);
    assert_eq!(go(&plain, Packing::Tar).expect("unpacked"), wanted);
    assert_eq!(go(&packed, Packing::TarGz).expect("unpacked"), wanted);
    let broken = go(&cut, Packing::TarGz);
    assert!(matches!(broken, Err(Problem::Damaged)), "{broken:?}");
}

#[test]
fn damage_inside_a_file_is_noticed() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("a.txt", stored).expect("added");
    zip.write_all(b"hello hello").expect("written");
    let mut bytes = zip.finish().expect("finished").into_inner();
    let at = bytes
        .windows(5)
        .position(|w| w == b"hello")
        .expect("stored as it is");
    bytes[at] = b'j';
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("t.zip");
    std::fs::write(&path, bytes).expect("written");
    let mut keeper = Keeper::default();
    let went = unpack(&path, Packing::Zip, None, &mut keeper);
    assert!(matches!(went, Err(Problem::Damaged)), "{went:?}");
    assert!(keeper.kept.is_empty(), "never finished");
}

#[test]
fn it_stops_when_the_receiver_has_enough() {
    for name in ["solid.7z", "d64.zip"] {
        let (path, packing) = sample(name);
        let mut keeper = Keeper {
            most: Some(0),
            ..Keeper::default()
        };
        let went = unpack(&path, packing, None, &mut keeper);
        assert!(matches!(went, Err(Problem::Stopped)), "{name}: {went:?}");
    }
}
