//! Against a real cloud drive in a scratch folder ([`super::pretend`]), which writes down every
//! download: what a listing says, and that looking at things never fetches anything.

use std::path::Path;

use shile_core::cloud::CloudStatus;
use shile_core::{Entry, EntryKind, Fs as _};

use super::pretend::PretendCloud;
use super::*;
use crate::file_ops::shortcut;
use crate::{WindowsFs, file_facts, file_icons, file_ids, file_start};

/// A pretend cloud in a scratch folder. `None` (the test is skipped, saying so) where Windows can't
/// make one: the scratch folder isn't on an NTFS drive, or the cloud service is turned off.
fn cloud(dir: &Path) -> Option<PretendCloud> {
    match PretendCloud::new(dir) {
        Ok(cloud) => Some(cloud),
        Err(e) => {
            eprintln!("skipped: no pretend cloud here ({e})");
            None
        }
    }
}

fn listed(dir: &Path, name: &str) -> Entry {
    let all = WindowsFs.read_dir(dir).expect("listed");
    let entry = all.into_iter().find(|e| e.name == name);
    entry.unwrap_or_else(|| panic!("{name} isn't listed"))
}

#[test]
fn a_listing_says_where_each_item_stands() {
    let dir = tempfile::tempdir().expect("temp folder");
    let root = dir.path().join("cloud");
    std::fs::create_dir(&root).expect("made");
    let Some(cloud) = cloud(&root) else {
        return;
    };
    cloud
        .add_online_file("", "online.txt", 5000)
        .expect("online");
    cloud.add_folder("", "unlisted", false).expect("folder");
    cloud.add_folder("", "listed", true).expect("folder");
    for (name, in_sync, kept) in [
        ("here.txt", true, false),
        ("kept.txt", true, true),
        ("waiting.txt", false, false),
    ] {
        std::fs::write(root.join(name), b"hello").expect("written");
        cloud
            .adopt(&root.join(name), in_sync, kept)
            .expect("adopted");
    }
    std::fs::write(root.join("new.txt"), b"hello").expect("written");

    let check = |name: &str, status: Option<CloudStatus>, online: bool| {
        let entry = listed(&root, name);
        let said = (entry.attributes.cloud, entry.attributes.online_only);
        assert_eq!(said, (status, online), "{name}");
        // One item looked at by itself (a live change) says the same.
        let alone = WindowsFs.metadata(&root.join(name)).expect("there");
        assert_eq!(alone.attributes, entry.attributes, "{name}");
        assert_ne!(entry.kind, EntryKind::Link, "{name}");
    };
    check("online.txt", Some(CloudStatus::OnlineOnly), true);
    check("unlisted", Some(CloudStatus::OnlineOnly), true);
    check("listed", Some(CloudStatus::OnThisPc), false);
    check("here.txt", Some(CloudStatus::OnThisPc), false);
    check("kept.txt", Some(CloudStatus::AlwaysKept), false);
    check("waiting.txt", Some(CloudStatus::Waiting), false);
    check("new.txt", None, false);
    assert_eq!(listed(&root, "online.txt").size, 5000);
    // The drive itself is an ordinary folder.
    assert_eq!(listed(dir.path(), "cloud").attributes.cloud, None);
    let asked = cloud.asked();
    assert!(asked.is_empty(), "asked the cloud for {asked:?}");
}

#[test]
fn looking_at_online_files_downloads_nothing() {
    let dir = tempfile::tempdir().expect("temp folder");
    crate::shell_open::com();
    // Ordinary shortcuts to what will be online files (made first: making one reads its target).
    let links = tempfile::tempdir().expect("temp folder");
    for name in ["a.exe", "a.jpg"] {
        let link = links.path().join(format!("{name}.lnk"));
        let target = dir.path().join(name);
        std::fs::write(&target, b"x").expect("written");
        shortcut::make(&link, &target).expect("shortcut");
        std::fs::remove_file(&target).expect("removed");
    }
    let root = dir.path();
    let Some(cloud) = cloud(root) else {
        return;
    };
    let names = [
        "a.txt", "a.jpg", "a.exe", "a.lnk", "a.ico", "a.pdf", "a.zip",
    ];
    for name in names {
        cloud.add_online_file("", name, 5000).expect("online");
    }
    for name in names {
        let path = root.join(name);
        assert_eq!(file_start::is_here(&path), Ok(false), "{name}");
        assert!(matches!(
            file_start::read_start(&path, 100),
            Ok(file_start::Start::NotHere)
        ));
        assert!(matches!(file_start::open_whole(&path), Ok(None)));
        let facts = file_facts::read(&path, true);
        assert!(!facts.downloaded, "{name}");
        let _id = file_ids::of(&path);
        let _icon = file_icons::icon_for_file(&path, 32);
        let _picture = crate::thumbnails::extract::thumbnail(&path, 96);
        let _previewer = crate::preview_handlers::previewer_for(&path);
    }
    for name in ["a.exe.lnk", "a.jpg.lnk"] {
        let link = links.path().join(name);
        let icon = file_icons::asked_again(|| file_icons::icon_for_file(&link, 32));
        assert!(icon.is_some(), "{name}");
        let _picture = crate::thumbnails::extract::thumbnail(&link, 96);
    }
    let asked = cloud.asked();
    assert!(asked.is_empty(), "asked the cloud for {asked:?}");
    // The pretend cloud does notice a download.
    assert_eq!(std::fs::read(root.join("a.txt")).expect("read").len(), 5000);
    let asked = cloud.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(!asked[0].list && asked[0].by.ends_with(".exe"), "{asked:?}");
    assert_eq!(
        listed(root, "a.txt").attributes.cloud,
        Some(CloudStatus::OnThisPc)
    );
}

#[test]
fn ordinary_items_have_no_status() {
    assert_eq!(status(0x20, 0), None);
    // Links aren't cloud items.
    assert_eq!(status(0x420, 0xA000_000C), None);
    assert!(!is_online_only(0x20));
    assert!(is_online_only(OFFLINE));
}
