//! Ejecting a drive (Phase 3 task 13), as Explorer's Eject does:
//!
//! - a USB stick or disk (or a disk in a hot-swap bay): Windows is asked to eject the device the
//!   drive is on ([`Method::Device`]), as "Safely Remove Hardware" does; it asks every program to
//!   let go first (Shile's own folder watches do, see [`crate::device_notice`]) and refuses if
//!   one doesn't;
//! - a disc drive: its tray opens ([`Method::Tray`]);
//! - a memory card in a built-in reader: the card is locked (only possible once nothing has a
//!   file on it open), its writes finished, and let go of ([`Method::Media`]).
//!
//! [`can_eject`] decides whether a drive gets an eject button; [`eject`] does it. Both may take a
//! moment (they ask Windows about the drive's hardware), so callers run them off the UI thread.
//! The drive Windows runs from is never ejected. Nothing on the drive is changed.

use std::time::Duration;

use shile_core::places::DriveKind;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_DevNode_Registry_PropertyW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_Request_Device_EjectW, CR_SUCCESS,
    PNP_VETO_TYPE,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_DEVICE_DISK, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_MEDIA_REMOVAL, PREVENT_MEDIA_REMOVAL,
    STORAGE_DEVICE_NUMBER,
};
use windows::core::PCWSTR;

/// How many times an eject is tried, and the pause between: a program may hold a file on the
/// drive for a moment (an icon being read, say).
const TRIES: u32 = 3;
const PAUSE: Duration = Duration::from_millis(400);
/// How many times a memory card's lock is tried (programs let go when told it's being locked).
const LOCK_TRIES: u32 = 10;
const LOCK_PAUSE: Duration = Duration::from_millis(200);
/// How far up from a disk its removable device is looked for.
const MAX_DEPTH: usize = 16;

/// What was ejected, for what to tell the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ejected {
    /// The device or card may be taken out now.
    SafeToRemove,
    /// The disc tray opened.
    TrayOpened,
}

/// Why a drive wasn't ejected.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EjectError {
    /// A program (or a window showing it) still has something on it open.
    #[error("something on the drive is still in use")]
    InUse,
    /// It isn't a drive that can be ejected (or it's the one Windows runs from).
    #[error("this drive can't be ejected")]
    NotEjectable,
    /// Windows said no, for another reason.
    #[error("{0}")]
    Failed(String),
}

/// How a drive is ejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    /// Eject the hardware device with this number (Windows' "device instance").
    Device(u32),
    /// Open the disc tray.
    Tray,
    /// Lock the card, finish its writes and let it go.
    Media,
}

/// Whether drive `letter` (of `kind`) can be ejected. **May be slow**: call off the UI thread.
pub fn can_eject(letter: char, kind: DriveKind) -> bool {
    method(letter, kind).is_some()
}

/// Ejects drive `letter`. **Blocks** (Windows asks every program to let go of the drive first):
/// call off the UI thread.
pub fn eject(letter: char, kind: DriveKind) -> Result<Ejected, EjectError> {
    match method(letter, kind).ok_or(EjectError::NotEjectable)? {
        Method::Device(device) => eject_device(device).map(|()| Ejected::SafeToRemove),
        Method::Tray => open_tray(letter).map(|()| Ejected::TrayOpened),
        Method::Media => let_go_of_card(letter).map(|()| Ejected::SafeToRemove),
    }
}

/// How drive `letter` would be ejected, if it can be.
fn method(letter: char, kind: DriveKind) -> Option<Method> {
    if is_system_drive(letter) {
        return None;
    }
    match kind {
        DriveKind::Optical => Some(Method::Tray),
        DriveKind::Removable | DriveKind::Local => {
            let device = disk_device(letter).and_then(removable_device);
            match (device, kind) {
                (Some(device), _) => Some(Method::Device(device)),
                (None, DriveKind::Removable) => Some(Method::Media),
                (None, _) => None,
            }
        }
        DriveKind::Network | DriveKind::Ram | DriveKind::Unknown => None,
    }
}

/// Whether `letter` is the drive Windows runs from.
fn is_system_drive(letter: char) -> bool {
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    system
        .chars()
        .next()
        .is_none_or(|s| s.eq_ignore_ascii_case(&letter))
}

// ─── Finding the hardware

/// The disk drive `letter` is on, as Windows' device number. `None` for a drive spread over
/// several disks, or one Windows can't say.
fn disk_device(letter: char) -> Option<u32> {
    let number = {
        // Asking for nothing but its number: opening it this way reads nothing from the drive.
        let volume = Handle::open(&format!(r"\\.\{letter}:"), 0)?;
        device_number(&volume)?
    };
    if number.DeviceType != FILE_DEVICE_DISK.0 {
        return None;
    }
    disk_interfaces()
        .into_iter()
        .find(|path| {
            Handle::open(path, 0)
                .and_then(|disk| device_number(&disk))
                .is_some_and(|n| {
                    n.DeviceNumber == number.DeviceNumber && n.DeviceType == number.DeviceType
                })
        })
        .and_then(|path| device_of_interface(&path))
}

/// The nearest device from `disk` upwards (itself included) that Windows says can be removed:
/// what "Safely Remove Hardware" would eject.
fn removable_device(disk: u32) -> Option<u32> {
    let mut device = disk;
    for _ in 0..MAX_DEPTH {
        if is_removable(device) {
            return Some(device);
        }
        let mut parent = 0u32;
        // SAFETY: `parent` is a local the call writes into.
        if unsafe { CM_Get_Parent(&raw mut parent, device, 0) } != CR_SUCCESS {
            return None;
        }
        device = parent;
    }
    None
}

fn is_removable(device: u32) -> bool {
    let mut capabilities = 0u32;
    let mut length = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: the buffer is a local u32 and `length` says its size.
    let result = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            device,
            CM_DRP_CAPABILITIES,
            None,
            Some((&raw mut capabilities).cast()),
            &raw mut length,
            0,
        )
    };
    result == CR_SUCCESS && capabilities & CM_DEVCAP_REMOVABLE.0 != 0
}

/// Every disk Windows has, by its interface path.
fn disk_interfaces() -> Vec<String> {
    let mut length = 0u32;
    // SAFETY: `length` is a local the call writes into; the GUID is a constant.
    let sized = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &raw mut length,
            &GUID_DEVINTERFACE_DISK,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if sized != CR_SUCCESS || length == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` is as long as Windows said the list is.
    let listed = unsafe {
        CM_Get_Device_Interface_ListW(
            &GUID_DEVINTERFACE_DISK,
            PCWSTR::null(),
            &mut buffer,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if listed != CR_SUCCESS {
        return Vec::new();
    }
    split_list(&buffer)
}

/// A list of strings, each ended by a zero, the whole list by another.
fn split_list(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The device an interface path belongs to.
fn device_of_interface(path: &str) -> Option<u32> {
    let wide = wide(path);
    let mut kind = DEVPROPTYPE::default();
    let mut id = [0u16; 400];
    let mut size = u32::try_from(id.len() * 2).unwrap_or(u32::MAX);
    // SAFETY: `wide` is null-terminated; `id` is a local buffer whose size in bytes is `size`.
    let found = unsafe {
        CM_Get_Device_Interface_PropertyW(
            PCWSTR(wide.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &raw mut kind,
            Some(id.as_mut_ptr().cast()),
            &raw mut size,
            0,
        )
    };
    if found != CR_SUCCESS {
        return None;
    }
    let mut device = 0u32;
    // SAFETY: `id` holds Windows' null-terminated id; `device` is a local the call writes into.
    let located = unsafe {
        CM_Locate_DevNodeW(
            &raw mut device,
            PCWSTR(id.as_ptr()),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    };
    (located == CR_SUCCESS).then_some(device)
}

fn device_number(handle: &Handle) -> Option<STORAGE_DEVICE_NUMBER> {
    let mut number = STORAGE_DEVICE_NUMBER::default();
    // SAFETY: the output is a local of the size given.
    unsafe {
        DeviceIoControl(
            handle.0,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&raw mut number).cast()),
            u32::try_from(size_of::<STORAGE_DEVICE_NUMBER>()).unwrap_or(0),
            None,
            None,
        )
    }
    .ok()?;
    Some(number)
}

// ─── Ejecting

/// Asks Windows to eject `device`, a few times if a program is slow to let go.
fn eject_device(device: u32) -> Result<(), EjectError> {
    let mut last = EjectError::InUse;
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(PAUSE);
        }
        let mut veto = PNP_VETO_TYPE::default();
        // Passing a buffer for the reason stops Windows showing its own message (Shile says it).
        let mut reason = [0u16; 260];
        // SAFETY: `veto` and `reason` are locals the call writes into.
        let result =
            unsafe { CM_Request_Device_EjectW(device, Some(&raw mut veto), Some(&mut reason), 0) };
        if result == CR_SUCCESS && veto.0 == 0 {
            return Ok(());
        }
        let by = split_list(&reason).into_iter().next().unwrap_or_default();
        log::info!(
            "eject refused (result {}, veto {} by {by})",
            result.0,
            veto.0
        );
        last = if veto.0 == 0 {
            EjectError::Failed(format!("Windows answered {}", result.0))
        } else {
            EjectError::InUse
        };
    }
    Err(last)
}

/// Opens a disc drive's tray.
fn open_tray(letter: char) -> Result<(), EjectError> {
    let drive = Handle::open(&format!(r"\\.\{letter}:"), GENERIC_READ.0)
        .ok_or_else(|| EjectError::Failed("the drive couldn't be opened".into()))?;
    control(&drive, IOCTL_STORAGE_EJECT_MEDIA, None::<&()>)
        .map_err(|e| EjectError::Failed(e.message()))
}

/// Locks a memory card (once nothing has it open), finishes its writes, lets it go and asks the
/// reader to release it. Unlocked when the handle closes.
fn let_go_of_card(letter: char) -> Result<(), EjectError> {
    let card = Handle::open(&format!(r"\\.\{letter}:"), GENERIC_READ.0 | GENERIC_WRITE.0)
        .ok_or_else(|| EjectError::Failed("Windows didn't allow it".into()))?;
    let mut locked = false;
    for attempt in 0..LOCK_TRIES {
        if attempt > 0 {
            std::thread::sleep(LOCK_PAUSE);
        }
        if control(&card, FSCTL_LOCK_VOLUME, None::<&()>).is_ok() {
            locked = true;
            break;
        }
    }
    if !locked {
        return Err(EjectError::InUse);
    }
    control(&card, FSCTL_DISMOUNT_VOLUME, None::<&()>)
        .map_err(|e| EjectError::Failed(e.message()))?;
    let allow = PREVENT_MEDIA_REMOVAL {
        PreventMediaRemoval: false,
    };
    if let Err(e) = control(&card, IOCTL_STORAGE_MEDIA_REMOVAL, Some(&allow)) {
        log::debug!("allowing the card out: {e}");
    }
    // Built-in readers often can't push a card out; it's safe to take out either way.
    if let Err(e) = control(&card, IOCTL_STORAGE_EJECT_MEDIA, None::<&()>) {
        log::debug!("asking the reader to release the card: {e}");
    }
    Ok(())
}

/// Sends a request with no output (and optionally an input) to an open drive.
fn control<T>(handle: &Handle, code: u32, input: Option<&T>) -> windows::core::Result<()> {
    let (pointer, size) = input.map_or((None, 0), |input| {
        (
            Some(std::ptr::from_ref(input).cast()),
            u32::try_from(size_of::<T>()).unwrap_or(0),
        )
    });
    let mut returned = 0u32;
    // SAFETY: the input, if any, is a live value of the size given; there's no output.
    unsafe {
        DeviceIoControl(
            handle.0,
            code,
            pointer,
            size,
            None,
            0,
            Some(&raw mut returned),
            None,
        )
    }
}

// ─── Handles

/// An open drive or device, closed when dropped.
struct Handle(HANDLE);

impl Handle {
    /// Opens `path` (`\\.\E:` or a device path) for `access`, sharing it with everyone.
    fn open(path: &str, access: u32) -> Option<Self> {
        let wide = wide(path);
        // SAFETY: `wide` is a null-terminated path that outlives the call.
        unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()
        .map(Self)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: opened by `Handle::open` and closed only here.
        if let Err(e) = unsafe { CloseHandle(self.0) } {
            log::debug!("closing a drive handle: {e}");
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_strings_is_split() {
        let list: Vec<u16> = "one\0two\0\0junk".encode_utf16().collect();
        assert_eq!(split_list(&list), vec!["one", "two"]);
        assert!(split_list(&[0, 0]).is_empty());
    }

    #[test]
    fn the_system_drive_is_never_ejectable() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().expect("a letter");
        assert!(!can_eject(letter, DriveKind::Local));
        assert!(!can_eject(letter, DriveKind::Removable));
        assert_eq!(
            eject(letter, DriveKind::Local),
            Err(EjectError::NotEjectable)
        );
    }

    #[test]
    fn network_and_ram_drives_are_not_ejectable() {
        assert!(!can_eject('Z', DriveKind::Network));
        assert!(!can_eject('R', DriveKind::Ram));
    }

    #[test]
    fn the_system_disk_is_found_among_the_disks() {
        // Not ejectable, but its hardware must still be found: proves the lookup works.
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().expect("a letter");
        assert!(!disk_interfaces().is_empty());
        assert!(disk_device(letter).is_some(), "the system disk's device");
    }

    /// Run by hand (`--ignored --nocapture`) to see which of this PC's drives get an eject button.
    #[test]
    #[ignore = "prints this PC's drives; nothing to check automatically"]
    fn print_which_drives_can_be_ejected() {
        for drive in crate::drives::list() {
            let device = disk_device(drive.letter);
            println!(
                "{}: {:?} disk device {device:?}, removable device {:?}, method {:?}",
                drive.letter,
                drive.kind,
                device.and_then(removable_device),
                method(drive.letter, drive.kind)
            );
        }
    }
}
