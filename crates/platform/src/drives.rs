//! The drives on this PC: which letters exist and what kind they are (instant), and each drive's
//! name, space and whether it can be ejected (which can be slow: a sleeping network drive, an
//! empty DVD drive). Ejecting itself is [`crate::eject`].
//!
//! [`list`] never waits on a drive. [`details`] may, so callers run it on a background thread,
//! one per drive, so one slow drive can't hold up the others.

use std::path::Path;

use shile_core::places::{Drive, DriveKind, Space};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::core::PCWSTR;

use crate::{connections, long_path};

/// `GetDriveTypeW` answers (from `winbase.h`).
mod drive_type {
    pub const REMOVABLE: u32 = 2;
    pub const FIXED: u32 = 3;
    pub const REMOTE: u32 = 4;
    pub const CDROM: u32 = 5;
    pub const RAMDISK: u32 = 6;
}

/// The drive letters in use and their kinds, without reading any drive, and the network drives
/// Windows remembers but hasn't connected ([`connections::remembered`]).
pub fn list() -> Vec<Drive> {
    let remembered = connections::remembered();
    ('A'..='Z')
        .filter_map(|letter| {
            let connected = in_use(letter);
            let share = remembered.iter().find(|(l, _)| *l == letter);
            if !connected && share.is_none() {
                return None;
            }
            let kind = if connected {
                kind_of(letter)
            } else {
                DriveKind::Network
            };
            let share = match (kind, share) {
                (DriveKind::Network, Some((_, share))) => Some(share.clone()),
                (DriveKind::Network, None) => connections::share_of(letter),
                _ => None,
            };
            Some(Drive {
                letter,
                kind,
                volume_label: None,
                space: None,
                ejectable: false,
                share,
                connected,
            })
        })
        .collect()
}

/// Whether a drive letter is in use now. Instant, as [`letters`] is.
pub fn in_use(letter: char) -> bool {
    let bit = (letter.to_ascii_uppercase() as u32).wrapping_sub('A' as u32);
    bit < 26 && letters() & (1 << bit) != 0
}

/// What kind of drive `letter` is. Instant: nothing is read from the drive.
pub(crate) fn kind_of(letter: char) -> DriveKind {
    let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
    // SAFETY: `root` is a null-terminated string that outlives the call.
    match unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } {
        drive_type::FIXED => DriveKind::Local,
        drive_type::REMOVABLE => DriveKind::Removable,
        drive_type::REMOTE => DriveKind::Network,
        drive_type::CDROM => DriveKind::Optical,
        drive_type::RAMDISK => DriveKind::Ram,
        _ => DriveKind::Unknown,
    }
}

/// Fills in a drive's name, space and whether it can be ejected. **May be slow** (network,
/// optical): call off the UI thread. A drive with no disc or card in it keeps name and space empty,
/// and so does a network drive that isn't connected.
pub fn details(mut drive: Drive) -> Drive {
    if !drive.connected {
        return drive;
    }
    let root = drive.root();
    drive.volume_label = volume_label(&root);
    drive.space = space(&root);
    drive.ejectable = crate::eject::can_eject(drive.letter, drive.kind);
    drive
}

/// The drive letters in use, as a bit mask (bit 0 is A:). Instant: reads nothing from any drive,
/// so it can be asked often to notice drives arriving and leaving.
pub fn letters() -> u32 {
    // SAFETY: no arguments; returns a bit mask of drive letters.
    unsafe { GetLogicalDrives() }
}

/// The internal drives: fixed disks that can't be ejected (the whole-PC index covers these, never
/// USB disks, cards, discs or network drives; S7). **May be slow** (asks each fixed disk whether
/// it's removable): call off the UI thread.
pub fn internal() -> Vec<char> {
    list()
        .into_iter()
        .filter(|d| d.kind == DriveKind::Local && !crate::eject::can_eject(d.letter, d.kind))
        .map(|d| d.letter)
        .collect()
}

/// The serial number Windows gave the drive at `root` when it was formatted, so a different disk
/// later given the same letter can be told apart. `None` if the drive doesn't answer.
pub fn serial(root: &Path) -> Option<u32> {
    let wide = long_path::wide(root);
    let mut serial = 0u32;
    // SAFETY: `wide` is a null-terminated root path; the serial output points at a local integer.
    // Nothing else is requested.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut serial),
            None,
            None,
            None,
        )
    }
    .ok()?;
    Some(serial)
}

/// The drive's file system (`NTFS`, `exFAT`…). `None` if the drive doesn't answer.
pub fn file_system(root: &Path) -> Option<String> {
    let wide = long_path::wide(root);
    let mut name = [0u16; 32];
    // SAFETY: `wide` is a null-terminated root path; `name` is a writable buffer whose length the
    // binding passes along. Nothing else is requested.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut name),
        )
    }
    .ok()?;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Some(String::from_utf16_lossy(name.get(..len)?))
}

fn volume_label(root: &Path) -> Option<String> {
    let wide = long_path::wide(root);
    let mut name = [0u16; 261];
    // SAFETY: `wide` is a null-terminated root path; `name` is a writable buffer whose length
    // the binding passes along. Nothing else is requested.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(wide.as_ptr()),
            Some(&mut name),
            None,
            None,
            None,
            None,
        )
    }
    .ok()?;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let label = String::from_utf16_lossy(name.get(..len)?);
    (!label.trim().is_empty()).then_some(label)
}

/// Total and free space (free = what this user may use, respecting quotas).
pub fn space(root: &Path) -> Option<Space> {
    let wide = long_path::wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is a null-terminated path; the two outputs point at local integers.
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    }
    .ok()?;
    Some(Space { total, free })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_drive_is_listed_with_space() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().expect("a drive letter");
        let drives = list();
        let drive = drives
            .into_iter()
            .find(|d| d.letter.eq_ignore_ascii_case(&letter))
            .expect("the system drive is listed");
        assert_eq!(drive.kind, DriveKind::Local);
        let detailed = details(drive);
        let space = detailed.space.expect("the system drive has space info");
        assert!(space.total > 0 && space.free <= space.total, "{space:?}");
    }

    #[test]
    fn the_system_drive_is_internal_and_has_a_serial() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().expect("a drive letter");
        assert!(internal().contains(&letter.to_ascii_uppercase()));
        let root = std::path::PathBuf::from(format!("{letter}:\\"));
        assert!(serial(&root).is_some_and(|s| s != 0));
    }

    #[test]
    fn letters_are_in_order_and_unique() {
        let letters: Vec<char> = list().iter().map(|d| d.letter).collect();
        let mut sorted = letters.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(letters, sorted);
    }
}
