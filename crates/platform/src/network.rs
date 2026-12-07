//! Finding the NETWORK section's places (PLAN.md §6, "Sidebar"):
//!
//! - [`saved_locations`]: the network folders the user saved with Explorer's "Add a network
//!   location". These live as small shortcut folders in the user's own profile, so reading them
//!   sends nothing over the network.
//! - [`find_computers`]: the computers Windows can see on the network, from Windows' own Network
//!   folder (the same discovery Explorer uses). This **does** send network traffic and can take
//!   several seconds, so the app calls it on its own thread, only for the NETWORK section, at
//!   start-up or when the user asks for a refresh (safety rule S7; the owner chose start-up on
//!   2026-12-02). It finds nothing when Windows' "Network discovery" is turned off.

use std::path::Path;

use shile_core::network::NetworkPlace;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_NetworkFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN_DESKTOPABSOLUTEPARSING,
};

use crate::{known_folders, shell_open};

/// The network locations the user saved in Windows. Saved web and FTP addresses are skipped
/// (they aren't folders Shile can open). Reads only the user's profile.
pub fn saved_locations() -> Vec<NetworkPlace> {
    known_folders::network_shortcuts().map_or_else(Vec::new, |folder| saved_in(&folder))
}

/// The saved locations inside `folder`. Windows saves each one as a folder holding a
/// `target.lnk`; a plain shortcut file dropped there counts too.
fn saved_in(folder: &Path) -> Vec<NetworkPlace> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut places = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let (name, shortcut) = if path.is_dir() {
            (entry.file_name(), path.join("target.lnk"))
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            let stem = path.file_stem().unwrap_or_default().to_owned();
            (stem, path)
        } else {
            continue;
        };
        let Some(target) = shell_open::shortcut_target(&shortcut) else {
            continue;
        };
        if let (Some(name), Some(target)) = (name.to_str(), target.to_str())
            && let Some(place) = NetworkPlace::saved(name, target)
        {
            places.push(place);
        }
    }
    places
}

/// Why looking for computers failed, in Windows' own words.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct DiscoveryError(pub String);

/// The computers Windows can see on the network. **Slow and uses the network**: call on a
/// thread of its own, and only when the user has the NETWORK section (see the module notes).
/// Devices that aren't computers (media players, printers, routers) are left out.
pub fn find_computers() -> Result<Vec<NetworkPlace>, DiscoveryError> {
    shell_open::com();
    let error = |e: windows::core::Error| DiscoveryError(e.message().trim().to_owned());
    // SAFETY: a valid known-folder id, no access token (the current user); COM is initialised
    // on this thread just above.
    let network: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_NetworkFolder, KF_FLAG_DEFAULT, None) }
            .map_err(error)?;
    // SAFETY: asking the Network folder for its item enumerator, with no bind context.
    let items: IEnumShellItems =
        unsafe { network.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems) }.map_err(error)?;
    let mut computers = Vec::new();
    loop {
        let mut slot = [None];
        let mut fetched = 0u32;
        // SAFETY: `slot` has room for exactly the one item asked for; `fetched` is a local.
        unsafe { items.Next(&mut slot, Some(&mut fetched)) }.map_err(error)?;
        let [Some(item)] = slot else {
            break;
        };
        if fetched == 0 {
            break;
        }
        if let Some(address) = parsing_name(&item)
            && let Some(computer) = NetworkPlace::computer(&address)
        {
            computers.push(computer);
        }
    }
    Ok(computers)
}

/// An item's full address as Windows writes it (`\\NAME` for a computer).
fn parsing_name(item: &IShellItem) -> Option<String> {
    // SAFETY: on success Windows returns a string we own and must free.
    let text = unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }.ok()?;
    // SAFETY: the string is valid and null-terminated until freed just below.
    let name = unsafe { text.to_string() }.ok();
    // SAFETY: frees the string Windows allocated for us, exactly once.
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    name
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt as _;

    use shile_core::network::NetworkPlaceKind;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface as _, PCWSTR};

    use super::*;

    /// Makes a shortcut at `link` pointing to `target`.
    fn make_shortcut(link: &Path, target: &str) {
        shell_open::com();
        let target_w: Vec<u16> = target.encode_utf16().chain([0]).collect();
        let link_w: Vec<u16> = link.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: test-only COM calls with null-terminated strings that outlive each call.
        unsafe {
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("shell link");
            shell_link
                .SetPath(PCWSTR(target_w.as_ptr()))
                .expect("set path");
            let persist: IPersistFile = shell_link.cast().expect("persist");
            persist.Save(PCWSTR(link_w.as_ptr()), true).expect("save");
        }
    }

    #[test]
    fn saved_locations_are_read_like_windows_stores_them() {
        let dir = tempfile::tempdir().expect("temp");
        // Windows' way: a folder named as the user chose, holding target.lnk.
        let saved = dir.path().join("Media on NAS");
        std::fs::create_dir(&saved).expect("mkdir");
        make_shortcut(&saved.join("target.lnk"), r"\\127.0.0.1\shile-test-media");
        // A plain shortcut file to a share counts too.
        make_shortcut(
            &dir.path().join("Backups.lnk"),
            r"\\127.0.0.1\shile-test-backups",
        );
        // A shortcut to a local folder isn't a network location.
        make_shortcut(&dir.path().join("Local.lnk"), &dir.path().to_string_lossy());
        // Folders without a shortcut and other files are ignored.
        std::fs::create_dir(dir.path().join("Empty")).expect("mkdir");
        std::fs::write(dir.path().join("notes.txt"), "x").expect("write");

        let mut places = saved_in(dir.path());
        places.sort_by(|a, b| a.name.cmp(&b.name));
        let found: Vec<(&str, String)> = places
            .iter()
            .map(|p| (p.name.as_str(), p.location.to_string()))
            .collect();
        assert_eq!(
            found,
            [
                ("Backups", r"\\127.0.0.1\shile-test-backups".to_owned()),
                ("Media on NAS", r"\\127.0.0.1\shile-test-media".to_owned()),
            ]
        );
        assert!(places.iter().all(|p| p.kind == NetworkPlaceKind::Saved));
    }

    #[test]
    fn a_missing_folder_has_no_saved_locations() {
        let dir = tempfile::tempdir().expect("temp");
        assert!(saved_in(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn the_real_saved_locations_can_be_read() {
        // Whatever this PC has saved: every one must be a network folder.
        for place in saved_locations() {
            assert!(place.location.to_string().starts_with(r"\\"), "{place:?}");
        }
    }

    /// Uses the network, so it only runs when asked: `cargo test -- --ignored find_computers`.
    #[test]
    #[ignore = "sends network traffic and takes seconds"]
    fn find_computers_on_this_network() {
        let started = std::time::Instant::now();
        let computers = find_computers().expect("the Network folder can be read");
        eprintln!("{} computers in {:?}", computers.len(), started.elapsed());
        for computer in computers {
            eprintln!("  {}", computer.location);
            assert!(computer.location.is_server());
        }
    }
}
