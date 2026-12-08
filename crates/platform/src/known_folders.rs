//! Asks Windows where the user's main folders are (Desktop, Documents, Downloads, …). Users and
//! OneDrive can move these, so their paths are never guessed. Also where saved network locations
//! and the list of recent files are kept.

use std::path::PathBuf;

use shile_core::places::KnownFolder;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_NetHood,
    FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Recent, FOLDERID_Startup, FOLDERID_Videos,
    KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// Where `folder` is, or `None` if Windows doesn't know (it can be missing on some setups).
/// Doesn't check that the folder exists, so it never waits on a disk or network.
pub fn path(folder: KnownFolder) -> Option<PathBuf> {
    let id: GUID = match folder {
        KnownFolder::Home => FOLDERID_Profile,
        KnownFolder::Desktop => FOLDERID_Desktop,
        KnownFolder::Documents => FOLDERID_Documents,
        KnownFolder::Downloads => FOLDERID_Downloads,
        KnownFolder::Pictures => FOLDERID_Pictures,
        KnownFolder::Music => FOLDERID_Music,
        KnownFolder::Videos => FOLDERID_Videos,
    };
    by_id(&id)
}

/// Where Windows keeps the network locations the user saved ("Network Shortcuts" in their
/// profile). Doesn't check that it exists.
pub fn network_shortcuts() -> Option<PathBuf> {
    by_id(&FOLDERID_NetHood)
}

/// Where Windows keeps its list of recently opened files (a shortcut per file, in the user's
/// profile). Doesn't check that it exists.
pub fn recent() -> Option<PathBuf> {
    by_id(&FOLDERID_Recent)
}

/// Where Windows keeps what the user wants started when they sign in. Doesn't check that it exists.
pub(crate) fn startup() -> Option<PathBuf> {
    by_id(&FOLDERID_Startup)
}

fn by_id(id: &GUID) -> Option<PathBuf> {
    // SAFETY: `id` is a valid known-folder GUID that lives for the call; no token means "the
    // current user". On success Windows returns a string we own and must free.
    let text = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    // SAFETY: the string is valid and null-terminated until freed just below.
    let path = unsafe { text.to_string() }.ok().map(PathBuf::from);
    // SAFETY: frees the string Windows allocated for us, exactly once.
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    path.filter(|p| !p.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_folder_is_known_and_contains_the_others_usually() {
        let home = path(KnownFolder::Home).expect("every user has a profile folder");
        assert!(home.is_absolute(), "{home:?}");
        for folder in KnownFolder::ALL {
            if let Some(p) = path(folder) {
                assert!(p.is_absolute(), "{folder:?}: {p:?}");
            }
        }
        let shortcuts = network_shortcuts().expect("every profile has a network shortcuts folder");
        assert!(shortcuts.is_absolute(), "{shortcuts:?}");
    }
}
