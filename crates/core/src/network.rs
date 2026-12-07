//! The sidebar's NETWORK section (PLAN.md §6, "Sidebar"): network locations saved in Windows
//! ("Add a network location" in Explorer) and computers found on the network.
//!
//! Plain values and their tidy-up rules: the platform layer finds them, the app draws them.
//! Mapped network drives aren't repeated here; they stay under DRIVES with the other letters.

use crate::navigation::{Location, Root};
use crate::sort::natural_cmp;

/// What a network place is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NetworkPlaceKind {
    /// A network folder saved in Windows by the user.
    Saved,
    /// A computer found on the network; opening it lists its shared folders.
    Computer,
}

/// One item in the NETWORK section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkPlace {
    /// What the sidebar shows.
    pub name: String,
    /// Where it leads (`\\server` or `\\server\share\…`).
    pub location: Location,
    /// Saved location or computer.
    pub kind: NetworkPlaceKind,
}

impl NetworkPlace {
    /// A network location saved in Windows, from its name and where it points. Only network
    /// folders count (`\\server\share\…`): saved web or FTP addresses aren't folders Shile can
    /// open, so they're skipped (`None`). An empty name falls back to the folder's own name.
    pub fn saved(name: &str, target: &str) -> Option<Self> {
        let target = target.trim();
        if !target.starts_with(r"\\") {
            return None;
        }
        let location = Location::parse(target, None).ok()?;
        if !is_network(&location) {
            return None;
        }
        let name = match name.trim() {
            "" => location.name(),
            name => name.to_owned(),
        };
        Some(Self {
            name,
            location,
            kind: NetworkPlaceKind::Saved,
        })
    }

    /// A computer found on the network, from the address Windows gives it (`\\NAME`). Anything
    /// else Windows finds there (media players, printers, routers) has a different kind of
    /// address, isn't a folder, and is skipped (`None`).
    pub fn computer(address: &str) -> Option<Self> {
        let name = address.trim().strip_prefix(r"\\")?;
        let location = Location::server(name)?;
        Some(Self {
            name: name.to_owned(),
            location,
            kind: NetworkPlaceKind::Computer,
        })
    }
}

/// Whether a location is across the network (a computer or a share), not on a drive letter.
fn is_network(location: &Location) -> bool {
    matches!(location.root(), Root::Server(_) | Root::Share { .. })
}

/// Puts places in sidebar order: saved locations first, then computers, each group by name in
/// natural order ("PC2" before "PC10"). A folder listed twice is kept once (its first entry).
pub fn arrange(mut places: Vec<NetworkPlace>) -> Vec<NetworkPlace> {
    places.sort_by(|a, b| {
        group(a.kind)
            .cmp(&group(b.kind))
            .then_with(|| natural_cmp(&a.name, &b.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut kept: Vec<NetworkPlace> = Vec::with_capacity(places.len());
    for place in places {
        if !kept.iter().any(|k| k.location.same_folder(&place.location)) {
            kept.push(place);
        }
    }
    kept
}

fn group(kind: NetworkPlaceKind) -> u8 {
    match kind {
        NetworkPlaceKind::Saved => 0,
        NetworkPlaceKind::Computer => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(places: &[NetworkPlace]) -> Vec<&str> {
        places.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn saved_locations_must_be_network_folders() {
        let media = NetworkPlace::saved("Media on NAS", r"\\nas\media\").expect("a share");
        assert_eq!(media.name, "Media on NAS");
        assert_eq!(media.location.to_string(), r"\\nas\media");
        assert_eq!(media.kind, NetworkPlaceKind::Saved);

        let unnamed = NetworkPlace::saved("  ", r"\\nas\media\films").expect("a folder");
        assert_eq!(unnamed.name, "films");
        let whole = NetworkPlace::saved("", r"\\nas").expect("a computer");
        assert_eq!(whole.name, r"\\nas");

        assert_eq!(
            NetworkPlace::saved("Web", "https://example.com/files"),
            None
        );
        assert_eq!(NetworkPlace::saved("FTP", "ftp://nas/files"), None);
        assert_eq!(NetworkPlace::saved("Local", r"C:\Users"), None);
        assert_eq!(NetworkPlace::saved("Broken", r"\\"), None);
        assert_eq!(NetworkPlace::saved("Bad", r"\\nas\me|dia"), None);
    }

    #[test]
    fn only_computers_with_plain_addresses_count() {
        let pc = NetworkPlace::computer(r"\\DESKTOP-42").expect("a computer");
        assert_eq!(pc.name, "DESKTOP-42");
        assert_eq!(pc.location.to_string(), r"\\DESKTOP-42");
        assert!(pc.location.is_server());
        assert_eq!(pc.kind, NetworkPlaceKind::Computer);

        // Media players and routers come with other kinds of address.
        assert_eq!(
            NetworkPlace::computer("::{031E4825-7B94-4DC3-B131-E946B44C8DD5}\\uuid:1234"),
            None
        );
        assert_eq!(NetworkPlace::computer("DESKTOP-42"), None);
        assert_eq!(NetworkPlace::computer(r"\\NAS\share"), None);
        assert_eq!(NetworkPlace::computer(r"\\"), None);
    }

    #[test]
    fn arranged_saved_first_then_by_name_without_repeats() {
        let places = vec![
            NetworkPlace::computer(r"\\PC10").expect("pc"),
            NetworkPlace::computer(r"\\pc2").expect("pc"),
            NetworkPlace::saved("Photos", r"\\nas\photos").expect("saved"),
            NetworkPlace::computer(r"\\NAS").expect("pc"),
            NetworkPlace::saved("Backups", r"\\nas\backups").expect("saved"),
            NetworkPlace::computer(r"\\nas").expect("same computer, other case"),
        ];
        let arranged = arrange(places);
        assert_eq!(
            names(&arranged),
            ["Backups", "Photos", "NAS", "pc2", "PC10"]
        );
    }
}
