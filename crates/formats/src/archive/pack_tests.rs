//! Tests for making archives: each is read back by the readers, which know 7-Zip's own (see
//! `unpack_tests`).

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::pack::{Giver, NewItem, Squeeze, pack};
use super::{Enough, Packing, Problem, Receiver, Stamp, What, list, unpack};

const PACKINGS: [Packing; 3] = [Packing::Zip, Packing::SevenZip, Packing::TarGz];
const SQUEEZES: [Squeeze; 3] = [Squeeze::Faster, Squeeze::Normal, Squeeze::Smallest];

/// Gives the files' contents; `stop_after` so many bytes it's had enough.
struct Files {
    contents: Vec<Vec<u8>>,
    at: (usize, usize),
    stop_after: Option<usize>,
}

impl Giver for Files {
    fn start(&mut self, index: usize) -> Result<u64, Enough> {
        let (file, read) = self.at;
        assert!(
            read == 0 || read == self.contents[file].len(),
            "the one before was read whole"
        );
        self.at = (index, 0);
        Ok(self.contents[index].len() as u64)
    }
    fn piece(&mut self, into: &mut [u8]) -> Result<usize, Enough> {
        if let Some(left) = &mut self.stop_after {
            *left = left.checked_sub(into.len()).ok_or(Enough)?;
        }
        let (file, read) = self.at;
        let rest = &self.contents[file][read..];
        // Never all that's asked for, as a disk may do.
        let n = rest.len().min(into.len()).min(100_000);
        into[..n].copy_from_slice(&rest[..n]);
        self.at.1 += n;
        Ok(n)
    }
}

#[derive(Default)]
struct Keeper(BTreeMap<usize, Vec<u8>>, usize);

impl Receiver for Keeper {
    fn wants(&self, _: usize) -> bool {
        true
    }
    fn start(&mut self, index: usize) -> Result<(), Enough> {
        self.1 = index;
        assert!(self.0.insert(index, Vec::new()).is_none());
        Ok(())
    }
    fn piece(&mut self, bytes: &[u8]) -> Result<(), Enough> {
        self.0.get_mut(&self.1).expect("started").extend(bytes);
        Ok(())
    }
    fn finish(&mut self) -> Result<(), Enough> {
        Ok(())
    }
    fn stopped(&self) -> bool {
        false
    }
}

fn changed() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn item(path: &str, contents: Option<&[u8]>) -> NewItem {
    NewItem {
        path: path.to_owned(),
        is_folder: contents.is_none(),
        size: contents.map_or(0, |c| c.len() as u64),
        modified: Some(changed()),
        clock: Some(Stamp::Clock {
            year: 2023,
            month: 11,
            day: 14,
            hour: 22,
            minute: 13,
            second: 20,
        }),
    }
}

/// Bytes that can't be packed much.
fn noise(len: usize) -> Vec<u8> {
    let mut x = 0x2545_F491_u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x >> 11) as u8
    };
    (0..len).map(|_| next()).collect()
}

fn sample() -> (Vec<NewItem>, Files) {
    let long = format!("in/{}/b.txt", "long name ".repeat(15).trim());
    let files: Vec<(&str, Option<Vec<u8>>)> = vec![
        ("in", None),
        ("in/a.txt", Some(b"hello".to_vec())),
        ("in/empty.txt", Some(Vec::new())),
        ("in/empty folder", None),
        (&long, Some("again and ".repeat(90_000).into_bytes())),
        ("née 日本.bin", Some(noise(700_000))),
    ];
    let items = files
        .iter()
        .map(|(path, contents)| item(path, contents.as_deref()))
        .collect();
    let contents = files
        .into_iter()
        .map(|(_, contents)| contents.unwrap_or_default())
        .collect();
    let giver = Files {
        contents,
        at: (0, 0),
        stop_after: None,
    };
    (items, giver)
}

fn packed(
    packing: Packing,
    squeeze: Squeeze,
    password: Option<&str>,
    items: &[NewItem],
    giver: &mut Files,
) -> Result<(tempfile::TempDir, PathBuf), Problem> {
    let mut out = Cursor::new(Vec::new());
    pack(&mut out, packing, squeeze, password, items, giver)?;
    let dir = tempfile::tempdir().expect("temp folder");
    let path = dir.path().join("made");
    std::fs::write(&path, out.into_inner()).expect("written");
    Ok((dir, path))
}

/// Checks that the archive at `path` gives back exactly `items`, with `contents`.
fn check(
    path: &std::path::Path,
    packing: Packing,
    password: Option<&str>,
    items: &[NewItem],
    contents: &[Vec<u8>],
) {
    let listed = list(path, packing, password, &mut || true).expect("listed");
    let mut keeper = Keeper::default();
    unpack(path, packing, password, &mut keeper).expect("unpacked");
    let back: BTreeMap<String, Option<Vec<u8>>> = listed
        .iter()
        .enumerate()
        .map(|(i, item)| {
            assert_eq!(item.modified, Some(Stamp::Moment(changed())), "{packing:?}");
            let place = item.path.trim_end_matches('/').to_owned();
            let kept = keeper.0.remove(&i);
            assert_eq!(kept.is_none(), item.what == What::Folder, "{place}");
            (place, kept)
        })
        .collect();
    let put: BTreeMap<String, Option<Vec<u8>>> = items
        .iter()
        .zip(contents)
        .map(|(item, bytes)| (item.path.clone(), (!item.is_folder).then(|| bytes.clone())))
        .collect();
    assert!(back == put, "{packing:?}: {:?}", back.keys());
}

#[test]
fn everything_comes_back_as_it_went_in() {
    for packing in PACKINGS {
        for squeeze in SQUEEZES {
            let (items, mut giver) = sample();
            let (_dir, path) = packed(packing, squeeze, None, &items, &mut giver).expect("packed");
            check(&path, packing, None, &items, &giver.contents);
        }
    }
}

#[test]
fn a_locked_one_opens_only_with_its_password() {
    for packing in [Packing::Zip, Packing::SevenZip] {
        let (items, mut giver) = sample();
        let key = Some("sécret 1");
        let (_dir, path) =
            packed(packing, Squeeze::Normal, key, &items, &mut giver).expect("packed");
        check(&path, packing, key, &items, &giver.contents);
        for wrong in [None, Some("secret 1")] {
            let mut keeper = Keeper::default();
            let opened = unpack(&path, packing, wrong, &mut keeper);
            assert!(opened.is_err(), "{packing:?} {wrong:?}");
        }
        let bytes = std::fs::read(&path).expect("read");
        assert!(!bytes.windows(5).any(|w| w == b"hello"));
        // A 7z's names are locked too; a zip's can't be.
        let listed = list(&path, packing, None, &mut || true);
        assert_eq!(listed.is_err(), packing == Packing::SevenZip);
    }
}

#[test]
fn a_big_one_packed_on_several_threads_comes_back() {
    // Past every chunk size but the biggest.
    let mut big = noise(1_000_000);
    while big.len() < 40_000_000 {
        let half = big.len().min(7_000_000);
        big.extend_from_within(..half);
        big.push(b'!');
    }
    let contents = vec![big, b"after".to_vec()];
    let items = [
        item("big", Some(&contents[0])),
        item("after", Some(&contents[1])),
    ];
    for squeeze in [Squeeze::Faster, Squeeze::Normal] {
        let mut giver = Files {
            contents: contents.clone(),
            at: (0, 0),
            stop_after: None,
        };
        let key = Some("k");
        let (_dir, path) =
            packed(Packing::SevenZip, squeeze, key, &items, &mut giver).expect("packed");
        check(&path, Packing::SevenZip, key, &items, &contents);
        // Told to stop part-way, it does.
        giver.at = (0, 0);
        giver.stop_after = Some(20_000_000);
        let stopped = packed(Packing::SevenZip, squeeze, None, &items, &mut giver);
        assert!(matches!(stopped, Err(Problem::Stopped)));
    }
}

#[test]
fn a_file_whose_size_changed_is_packed_as_it_is_now() {
    for packing in PACKINGS {
        let contents = vec![Vec::new(), b"grown".to_vec(), b"same".to_vec()];
        let items = [
            item("shrunk", Some(b"was something")),
            item("grown", Some(b"")),
            item("same", Some(b"same")),
        ];
        let mut giver = Files {
            contents: contents.clone(),
            at: (0, 0),
            stop_after: None,
        };
        let (_dir, path) =
            packed(packing, Squeeze::Normal, None, &items, &mut giver).expect("packed");
        check(&path, packing, None, &items, &contents);
    }
}

/// A disk with room for only so much.
struct Full(Cursor<Vec<u8>>, u64);

impl std::io::Write for Full {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.0.position() + buf.len() as u64 > self.1 {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::io::Seek for Full {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn stopping_and_a_full_disk_are_told_apart() {
    for packing in PACKINGS {
        let (items, mut giver) = sample();
        giver.stop_after = Some(1_500_000);
        let stopped = packed(packing, Squeeze::Normal, None, &items, &mut giver);
        assert!(matches!(stopped, Err(Problem::Stopped)), "{packing:?}");

        let (items, mut giver) = sample();
        let full = Full(Cursor::new(Vec::new()), 300_000);
        let went = pack(full, packing, Squeeze::Normal, None, &items, &mut giver);
        match went {
            Err(Problem::Io(e)) => assert_eq!(e.kind(), std::io::ErrorKind::StorageFull),
            other => panic!("{packing:?}: {other:?}"),
        }
    }
}
