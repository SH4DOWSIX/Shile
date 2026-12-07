//! The places the sidebar offers: the user's main folders and the drives (DESIGN.md, "Sidebar").
//!
//! Plain values: the platform layer fills them in from Windows, the app draws them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::format;
use crate::navigation::Location;

/// One of the user's main folders, as Windows knows them ("known folders"). Stored in the
/// favorites list by name (`"downloads"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownFolder {
    /// The user's own folder (`C:\Users\name`).
    Home,
    /// Desktop.
    Desktop,
    /// Documents.
    Documents,
    /// Downloads.
    Downloads,
    /// Pictures.
    Pictures,
    /// Music.
    Music,
    /// Videos.
    Videos,
}

impl KnownFolder {
    /// All of them, in sidebar order.
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Desktop,
        Self::Documents,
        Self::Downloads,
        Self::Pictures,
        Self::Music,
        Self::Videos,
    ];
}

/// A known folder, once Windows has said where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownPlace {
    /// Which folder.
    pub folder: KnownFolder,
    /// Where it is.
    pub location: Location,
}

/// What kind of drive a letter is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriveKind {
    /// An internal disk.
    Local,
    /// A USB stick or memory card.
    Removable,
    /// A mapped network share.
    Network,
    /// A CD, DVD or Blu-ray drive.
    Optical,
    /// A RAM disk.
    Ram,
    /// Something Windows doesn't classify.
    Unknown,
}

/// A drive and, once read, its name and space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Its letter, uppercase.
    pub letter: char,
    /// What kind it is.
    pub kind: DriveKind,
    /// Its name ("Windows", "Backup"), if it has one and it has been read.
    pub volume_label: Option<String>,
    /// Total and free bytes, once read (`None` while unknown, or for an empty card reader).
    pub space: Option<Space>,
    /// Windows can eject it (a USB stick or disk, a memory card, a disc drive), once read. Never
    /// the drive Windows runs from.
    pub ejectable: bool,
    /// The shared folder a network drive leads to (`\\nas\media`).
    pub share: Option<String>,
    /// `false` for a network drive Windows remembers but hasn't connected: opening it does.
    pub connected: bool,
}

/// A drive's size and free space, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Space {
    /// Total size.
    pub total: u64,
    /// Free space available to the user.
    pub free: u64,
}

impl Drive {
    /// The drive's root folder.
    pub fn location(&self) -> Location {
        Location::drive(self.letter).unwrap_or_default()
    }

    /// The root as a path (`C:\`).
    pub fn root(&self) -> PathBuf {
        self.location().path()
    }

    /// The sidebar label the way Explorer writes it: "Windows (C:)", or "Local Disk (C:)" when
    /// the drive has no name. A network drive goes by its shared folder's name ("media (Z:)"), as
    /// its own is the name of a disk in the other computer. `kind_names` gives the fallback name for each kind.
    pub fn label(&self, kind_name: impl Fn(DriveKind) -> &'static str) -> String {
        let shared = self.share.as_deref().and_then(|s| s.rsplit('\\').next());
        let name = shared
            .or(self.volume_label.as_deref())
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| kind_name(self.kind));
        format!("{name} ({}:)", self.letter)
    }

    /// How full it is, from 0 to 1, when known.
    pub fn used_fraction(&self) -> Option<f32> {
        let space = self.space?;
        if space.total == 0 {
            return None;
        }
        let used = space.total.saturating_sub(space.free);
        Some((used as f64 / space.total as f64) as f32)
    }

    /// Free space as text ("123 GB"), when known.
    pub fn free_text(&self) -> Option<String> {
        self.space.map(|s| format::size(s.free))
    }

    /// Total size as text ("931 GB"), when known.
    pub fn total_text(&self) -> Option<String> {
        self.space.map(|s| format::size(s.total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(kind: DriveKind) -> &'static str {
        match kind {
            DriveKind::Local => "Local Disk",
            DriveKind::Removable => "USB Drive",
            _ => "Drive",
        }
    }

    fn drive(letter: char, kind: DriveKind) -> Drive {
        Drive {
            letter,
            kind,
            volume_label: None,
            space: None,
            ejectable: false,
            share: None,
            connected: true,
        }
    }

    #[test]
    fn labels_like_explorer() {
        let mut c = drive('C', DriveKind::Local);
        assert_eq!(c.label(name), "Local Disk (C:)");
        c.volume_label = Some("Windows".into());
        assert_eq!(c.label(name), "Windows (C:)");
        c.volume_label = Some("   ".into());
        assert_eq!(c.label(name), "Local Disk (C:)");
        let mut z = drive('Z', DriveKind::Network);
        assert_eq!(z.label(name), "Drive (Z:)");
        z.volume_label = Some("Volume1".into());
        z.share = Some(r"\\nas\media".into());
        assert_eq!(z.label(name), "media (Z:)");
        assert_eq!(
            drive('E', DriveKind::Removable).label(name),
            "USB Drive (E:)"
        );
    }

    #[test]
    fn usage_and_free_space() {
        let mut d = drive('D', DriveKind::Local);
        assert_eq!(d.used_fraction(), None);
        assert_eq!(d.free_text(), None);
        d.space = Some(Space {
            total: 1000,
            free: 250,
        });
        assert_eq!(d.used_fraction(), Some(0.75));
        assert_eq!(d.free_text().as_deref(), Some("250 bytes"));
        assert_eq!(d.total_text().as_deref(), Some("1000 bytes"));
        d.space = Some(Space { total: 0, free: 0 });
        assert_eq!(d.used_fraction(), None);
    }

    #[test]
    fn root_location() {
        assert_eq!(drive('d', DriveKind::Local).location().to_string(), r"D:\");
        let lower = Drive {
            letter: 'e',
            ..drive('E', DriveKind::Local)
        };
        assert_eq!(lower.root(), PathBuf::from(r"E:\"));
    }
}
