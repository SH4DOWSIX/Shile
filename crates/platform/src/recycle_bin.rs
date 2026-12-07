//! What's in the Recycle Bin (Phase 3 task 11), read from the drives themselves.
//!
//! Each drive keeps the user's recycled items in `X:\$Recycle.Bin\<user's SID>`: the item under a
//! made-up `$R…` name, and beside it a `$I…` record saying where it came from, when and how big
//! (read by [`shile_core::recycle_bin`]). [`read`] lists those folders on every local and
//! removable drive (never network or optical ones: Windows keeps no Bin there, and asking a sleeping
//! one could take long). Only the user's own folder is read, as Explorer shows only theirs.
//!
//! Reading touches nothing: no item is opened apart from the small records. Call it on a helper
//! thread; it reads one folder per drive.
//!
//! Not covered: the Bins Windows keeps inside folders redirected to a network share (a Documents
//! folder moved to a server); Explorer shows those too.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use shile_core::file_ops::paths;
use shile_core::fs::Fs as _;
use shile_core::places::DriveKind;
use shile_core::recycle_bin::{self, Recycled};
use shile_core::{Entry, FsError};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

use crate::{WindowsFs, drives};

/// The Recycle Bin as read just now.
#[derive(Clone, Debug, Default)]
pub struct BinContents {
    /// Every item found, in no particular order.
    pub items: Vec<Recycled>,
    /// The user's Bin folder on each drive that has one (to watch for changes).
    pub folders: Vec<PathBuf>,
    /// Drives whose Bin couldn't be read (other than having none), with why.
    pub failures: Vec<(PathBuf, FsError)>,
}

/// Reads the Recycle Bin on every local and removable drive. **Slow-ish**: call off the UI thread.
pub fn read() -> BinContents {
    let mut contents = BinContents::default();
    let Some(sid) = user_sid() else {
        log::warn!("couldn't tell who the user is, so the Recycle Bin can't be read");
        return contents;
    };
    for (folder, removable) in bin_folders(&sid) {
        match read_folder(&folder) {
            Ok(items) => {
                contents.items.extend(items);
                contents.folders.push(folder);
            }
            // Nothing was ever recycled on that drive (or it has no disc or card in it).
            Err(FsError::NotFound | FsError::Unreachable | FsError::TimedOut) => {}
            // A card reader with no card, a stick pulled out while reading.
            Err(error) if removable => {
                log::debug!("no Recycle Bin read at {}: {error}", folder.display());
            }
            Err(error) => {
                log::warn!(
                    "couldn't read the Recycle Bin at {}: {error}",
                    folder.display()
                );
                contents.failures.push((folder, error));
            }
        }
    }
    contents
}

/// Whether the Recycle Bin holds anything, and the user's Bin folders that exist (to watch).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BinPeek {
    /// Some drive's Bin has at least one item.
    pub has_items: bool,
    pub folders: Vec<PathBuf>,
}

/// A quick look at the Recycle Bin, for its button's empty / full icon: much cheaper than [`read`]
/// (no record is opened; each folder's listing stops at the first record). Call off the UI thread.
pub fn peek() -> BinPeek {
    let mut peek = BinPeek::default();
    let Some(sid) = user_sid() else {
        return peek;
    };
    for (folder, _) in bin_folders(&sid) {
        let Ok(listing) = std::fs::read_dir(&folder) else {
            continue;
        };
        if !peek.has_items {
            let names: Vec<OsString> = listing.flatten().map(|entry| entry.file_name()).collect();
            peek.has_items = holds_an_item(&names);
        }
        peek.folders.push(folder);
    }
    peek
}

/// Whether a Bin folder listing `names` holds a recycled item: a record (`$I…`) with its item
/// (`$R…`) beside it. Records left behind without their item don't count, as [`read_folder`]
/// skips them (drives often keep some).
fn holds_an_item(names: &[OsString]) -> bool {
    let present: std::collections::HashSet<OsString> = names.iter().map(|name| key(name)).collect();
    names
        .iter()
        .filter_map(|name| recycle_bin::stored_name(name))
        .any(|stored| present.contains(&key(&stored)))
}

/// The user's Bin folder on each drive that can have one, and whether that drive is removable.
fn bin_folders(sid: &str) -> Vec<(PathBuf, bool)> {
    drives::list()
        .into_iter()
        .filter(|drive| {
            matches!(
                drive.kind,
                DriveKind::Local | DriveKind::Removable | DriveKind::Ram
            )
        })
        .map(|drive| {
            let folder = drive.root().join("$Recycle.Bin").join(sid);
            (folder, drive.kind == DriveKind::Removable)
        })
        .collect()
}

/// The items in one Bin folder: each record whose stored item is there (a record left behind
/// without its item is skipped, as is anything that isn't a record).
pub fn read_folder(folder: &Path) -> Result<Vec<Recycled>, FsError> {
    let entries = WindowsFs.read_dir(folder)?;
    let stored: HashMap<OsString, &Entry> = entries
        .iter()
        .map(|entry| (key(&entry.real_name()), entry))
        .collect();
    let mut items = Vec::new();
    for entry in &entries {
        if entry.kind != shile_core::EntryKind::File {
            continue;
        }
        let Some(stored_name) = recycle_bin::stored_name(&entry.real_name()) else {
            continue;
        };
        let Some(&stored_entry) = stored.get(&key(&stored_name)) else {
            continue;
        };
        let record_path = entry.path_in(folder);
        let bytes = match std::fs::read(&record_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                log::debug!(
                    "skipped Recycle Bin record {}: {error}",
                    record_path.display()
                );
                continue;
            }
        };
        let Some(record) = recycle_bin::parse_record(&bytes) else {
            log::debug!(
                "skipped unreadable Recycle Bin record {}",
                record_path.display()
            );
            continue;
        };
        let stored_path = stored_entry.path_in(folder);
        if let Some(item) = Recycled::new(record, stored_path, stored_entry.clone()) {
            items.push(item);
        }
    }
    Ok(items)
}

/// The Bin's items stored at `stored` (`…\$Recycle.Bin\<user>\$R…` paths, as a cut in the Bin
/// puts on the clipboard), read from their records, in the same order. `None` unless every path
/// is an item stored in a Bin with its record beside it. Reads each Bin folder once: call off the
/// UI thread.
pub fn stored_items(stored: &[PathBuf]) -> Option<Vec<Recycled>> {
    if stored.is_empty() || !stored.iter().all(|path| recycle_bin::is_stored_item(path)) {
        return None;
    }
    let mut read: HashMap<PathBuf, Vec<Recycled>> = HashMap::new();
    let mut items = Vec::with_capacity(stored.len());
    for path in stored {
        let folder = path.parent()?.to_path_buf();
        if !read.contains_key(&folder) {
            let listed = read_folder(&folder).ok()?;
            read.insert(folder.clone(), listed);
        }
        let wanted = paths::key(path);
        let found = read
            .get(&folder)?
            .iter()
            .find(|item| paths::key(&item.stored) == wanted)?;
        items.push(found.clone());
    }
    Some(items)
}

/// A name as Windows matches it in a folder (letter case ignored).
fn key(name: &std::ffi::OsStr) -> OsString {
    shile_core::file_ops::paths::part(name)
}

/// The signed-in user's security id as text ("S-1-5-21-…"), which names their Bin folders.
fn user_sid() -> Option<String> {
    // SAFETY: the token handle is closed below; the buffer is sized by the first call and holds a
    // TOKEN_USER whose SID points inside it; the string Windows allocates is freed with LocalFree.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut needed = 0u32;
        // Fails (buffer too small), telling the size needed: the error is expected.
        if GetTokenInformation(token, TokenUser, None, 0, &mut needed).is_ok() {
            log::debug!("asking for the token's size unexpectedly succeeded");
        }
        // u64s keep the buffer aligned for TOKEN_USER.
        let mut buffer = vec![0u64; (needed as usize).div_ceil(8).max(1)];
        let got = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        );
        if let Err(e) = CloseHandle(token) {
            log::debug!("closing the process token failed: {e}");
        }
        got.ok()?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let sid = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_left_without_their_item_dont_make_the_bin_full() {
        let names = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(!holds_an_item(&names(&["desktop.ini"])));
        assert!(!holds_an_item(&names(&[
            "$I1UG6N4",
            "$I2AWFC5.txt",
            "desktop.ini"
        ])));
        assert!(holds_an_item(&names(&["$I2AWFC5.txt", "$R2AWFC5.txt"])));
        // The rest of the name matches in any letter case, as on the disk.
        assert!(holds_an_item(&names(&["$IABC.TXT", "$Rabc.txt"])));
        // An item without its record isn't one Windows can restore either.
        assert!(!holds_an_item(&names(&["$RABC.txt"])));
    }

    fn record(original: &str, size: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(2u64.to_le_bytes());
        bytes.extend(size.to_le_bytes());
        bytes.extend(133_000_000_000_000_000u64.to_le_bytes());
        let units: Vec<u16> = original.encode_utf16().chain([0]).collect();
        bytes.extend(u32::try_from(units.len()).expect("short").to_le_bytes());
        bytes.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        bytes
    }

    #[test]
    fn items_pasted_from_a_bin_are_found_by_where_they_are_stored() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("$Recycle.Bin").join("S-1-5-21-9");
        std::fs::create_dir_all(&folder).expect("mkdir");
        std::fs::write(folder.join("$IAAA111.txt"), record(r"C:\Users\me\a.txt", 5))
            .expect("write");
        std::fs::write(folder.join("$RAAA111.txt"), "hello").expect("write");
        std::fs::write(folder.join("$IBBB222"), record(r"D:\Photos", 900)).expect("write");
        std::fs::create_dir(folder.join("$RBBB222")).expect("mkdir");
        // An item whose record has gone.
        std::fs::write(folder.join("$RCCC333.txt"), "x").expect("write");

        let found = stored_items(&[folder.join("$RBBB222"), folder.join("$RAaa111.TXT")])
            .expect("both found");
        let names: Vec<&str> = found.iter().map(|item| item.entry.name.as_str()).collect();
        assert_eq!(names, ["Photos", "a.txt"], "in the order asked");
        assert_eq!(found[1].original_folder, PathBuf::from(r"C:\Users\me"));

        // Not every item has a record, or one isn't in a Bin at all: an ordinary paste.
        let without_record = [folder.join("$RAAA111.txt"), folder.join("$RCCC333.txt")];
        assert!(stored_items(&without_record).is_none());
        let outside = dir.path().join("$RAAA111.txt");
        std::fs::write(&outside, "x").expect("write");
        assert!(stored_items(&[outside]).is_none());
        assert!(stored_items(&[]).is_none());
    }

    #[test]
    fn knows_who_the_user_is() {
        let sid = user_sid().expect("a SID");
        assert!(sid.starts_with("S-1-"), "{sid}");
    }

    #[test]
    fn reads_a_bin_shaped_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path();
        std::fs::write(folder.join("$IAAA111.txt"), record(r"C:\Users\me\a.txt", 5))
            .expect("write");
        std::fs::write(folder.join("$RAAA111.txt"), "hello").expect("write");
        std::fs::write(folder.join("$IBBB222"), record(r"D:\Photos", 900)).expect("write");
        std::fs::create_dir(folder.join("$RBBB222")).expect("mkdir");
        // A record whose item has gone, a broken record and Windows' own file: all skipped.
        std::fs::write(folder.join("$ICCC333.txt"), record(r"C:\gone.txt", 1)).expect("write");
        std::fs::write(folder.join("$IDDD444.txt"), b"junk").expect("write");
        std::fs::write(folder.join("$RDDD444.txt"), b"x").expect("write");
        std::fs::write(folder.join("desktop.ini"), b"x").expect("write");

        let mut items = read_folder(folder).expect("read");
        items.sort_by(|a, b| a.entry.name.cmp(&b.entry.name));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].entry.name, "Photos");
        assert!(items[0].entry.is_dir());
        assert_eq!(items[0].entry.size, 900);
        assert_eq!(items[0].original_folder, PathBuf::from(r"D:\"));
        assert_eq!(items[0].stored, folder.join("$RBBB222"));
        assert_eq!(items[1].entry.name, "a.txt");
        assert_eq!(items[1].original_folder, PathBuf::from(r"C:\Users\me"));
        assert!(items[1].deleted.is_some());
        assert!(
            items[1].entry.modified.is_some(),
            "dates from the stored item"
        );
    }

    #[test]
    fn a_missing_folder_is_not_found() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(matches!(
            read_folder(&dir.path().join("nope")),
            Err(FsError::NotFound)
        ));
    }

    /// Reads the real Recycle Bin (whatever is in it): it must not fail.
    #[test]
    fn reads_the_real_bin() {
        let contents = read();
        assert!(contents.failures.is_empty(), "{:?}", contents.failures);
    }
}
