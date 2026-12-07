//! The thumbnail helper for real: Shile's own exe started as `--thumb-host`, asked for
//! thumbnails of files made in a temporary folder (Phase 4 task 1).
//!
//! This lives with the app because only here does Cargo say where `shile.exe` is built.

// A test: anything unexpected should stop it loudly.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use shile_core::thumbnails::cache::Cached;
use shile_core::thumbnails::{FileStamp, ThumbKey};
use shile_platform::thumbnails::ThumbnailWorker;

/// A 64 × 32 bitmap picture: red on the left half, blue on the right.
fn bitmap_file(path: &Path) {
    let (width, height) = (64u32, 32u32);
    let row = width * 3;
    let pixels = row * height;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&(54 + pixels).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&54u32.to_le_bytes());
    bytes.extend_from_slice(&40u32.to_le_bytes());
    bytes.extend_from_slice(&(width as i32).to_le_bytes());
    bytes.extend_from_slice(&(height as i32).to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&24u16.to_le_bytes());
    bytes.extend_from_slice(&[0; 24]);
    for _ in 0..height {
        for x in 0..width {
            // Blue, green, red.
            bytes.extend_from_slice(if x < width / 2 {
                &[0, 0, 255]
            } else {
                &[255, 0, 0]
            });
        }
    }
    std::fs::write(path, bytes).expect("picture written");
}

fn key(path: PathBuf, size: u32) -> ThumbKey {
    let meta = std::fs::metadata(&path).ok();
    ThumbKey::new(
        FileStamp {
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            len: meta.map_or(0, |m| m.len()),
            path,
            online_only: false,
        },
        size,
    )
}

#[test]
fn the_helper_makes_thumbnails_and_says_when_there_are_none() {
    let folder = tempfile::tempdir().expect("temp folder");
    let picture = folder.path().join("picture.bmp");
    bitmap_file(&picture);
    let text = folder.path().join("notes.txt");
    std::fs::write(&text, "no picture here").expect("text written");

    let (tx, rx) = mpsc::channel::<(ThumbKey, Cached)>();
    let tx = std::sync::Mutex::new(tx);
    let worker = ThumbnailWorker::start_from(
        PathBuf::from(env!("CARGO_BIN_EXE_shile")),
        "test-thumbnails",
        64 * 1024 * 1024,
        Arc::new(move |key, thumb| {
            let _gone = tx.lock().unwrap().send((key.clone(), thumb.clone()));
        }),
    )
    .expect("worker");

    let keys = [
        key(picture.clone(), 64),
        key(text, 64),
        key(folder.path().join("missing.bmp"), 64),
    ];
    for key in &keys {
        worker.request(key.clone());
    }
    let mut answers = Vec::new();
    for _ in &keys {
        answers.push(rx.recv_timeout(Duration::from_secs(30)).expect("an answer"));
    }
    let answer = |key: &ThumbKey| {
        answers
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, thumb)| thumb.clone())
            .expect("answered")
    };

    let thumb = answer(&keys[0]).expect("the picture has a thumbnail");
    assert!(thumb.is_whole());
    assert_eq!(
        thumb.width.max(thumb.height),
        64,
        "{}x{}",
        thumb.width,
        thumb.height
    );
    assert!(
        thumb.width > thumb.height,
        "keeps its shape: {}x{}",
        thumb.width,
        thumb.height
    );
    // The middle of the left quarter is red and solid.
    let at = |x: u32, y: u32| {
        let i = ((y * thumb.width + x) * 4) as usize;
        &thumb.bgra[i..i + 4]
    };
    let left = at(thumb.width / 4, thumb.height / 2);
    assert!(
        left[2] > 200 && left[0] < 60 && left[3] == 255,
        "left {left:?}"
    );
    let right = at(thumb.width * 3 / 4, thumb.height / 2);
    assert!(right[0] > 200 && right[2] < 60, "right {right:?}");

    assert_eq!(answer(&keys[1]), None, "a text file has no thumbnail");
    assert_eq!(answer(&keys[2]), None, "nor does a missing file");

    // Remembered: asking again sends nothing.
    assert!(worker.cached(&keys[0]).is_some_and(|t| t.is_some()));
    assert_eq!(worker.cached(&keys[1]), Some(None));
    worker.request(keys[0].clone());
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
}

#[test]
fn a_helper_that_keeps_dying_means_no_thumbnail_not_a_loop() {
    // A program that isn't a helper: it ends at once (complaining about `--thumb-host`), as a
    // helper would if an add-on crashed it. Each file is tried in two helpers, then given up.
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let not_a_helper = Path::new(&windir).join(r"System32\whoami.exe");
    let (tx, rx) = mpsc::channel::<(ThumbKey, Cached)>();
    let tx = std::sync::Mutex::new(tx);
    let worker = ThumbnailWorker::start_from(
        not_a_helper,
        "test-thumbnails-dying",
        1024 * 1024,
        Arc::new(move |key, thumb| {
            let _gone = tx.lock().unwrap().send((key.clone(), thumb.clone()));
        }),
    )
    .expect("worker");
    let first = key(PathBuf::from(r"C:\nowhere\a.jpg"), 64);
    let second = key(PathBuf::from(r"C:\nowhere\b.jpg"), 64);
    worker.request(first.clone());
    worker.request(second.clone());
    let mut given_up = Vec::new();
    for _ in 0..2 {
        let (key, thumb) = rx.recv_timeout(Duration::from_secs(30)).expect("given up");
        assert_eq!(thumb, None);
        given_up.push(key);
    }
    assert!(given_up.contains(&first) && given_up.contains(&second));
    assert_eq!(worker.cached(&first), Some(None), "not asked about again");
}
