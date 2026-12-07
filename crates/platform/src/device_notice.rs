//! Windows' warnings about the drive under an open handle (Phase 3 task 13): the drive is about to
//! be ejected, locked (formatting, a disk check) or dismounted; that was called off; or it's gone.
//!
//! Windows won't eject a USB stick while any program holds something on it open, so a program
//! that keeps folders open (Shile does, to watch them) must let go when asked, and may open them
//! again if the removal is called off. Explorer does the same. [`on_device`] asks Windows to tell
//! a callback about one open handle; the folder watcher ([`crate::watcher`]) uses it for every
//! folder it watches.
//!
//! Windows calls back on a thread of its own. [`DeviceNotice::Release`] must be dealt with before
//! the callback returns (the handle closed), because Windows decides whether the eject may go
//! ahead once every program has answered. Stopping the notices ([`DeviceWatch`] dropped) never
//! blocks: Windows waits for a callback in progress before it stops one, so it's done on a
//! thread kept for that.
//!
//! Only listens: nothing here touches a drive.

use std::sync::OnceLock;
use std::sync::mpsc;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICECUSTOMEVENT, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE,
    CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE,
    CM_NOTIFY_ACTION_DEVICEREMOVEPENDING, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_1, CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::UI::WindowsAndMessaging::{
    GUID_IO_VOLUME_DISMOUNT, GUID_IO_VOLUME_DISMOUNT_FAILED, GUID_IO_VOLUME_LOCK,
    GUID_IO_VOLUME_LOCK_FAILED, GUID_IO_VOLUME_UNLOCK,
};

/// What Windows says about the drive under a handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceNotice {
    /// Close the handle now: the drive is about to be ejected, locked or dismounted. Must be done
    /// before the callback returns.
    Release,
    /// The eject, lock or dismount was called off (or is over): the handle may be opened again.
    Reopen,
    /// The drive has gone (ejected or pulled out).
    Gone,
}

/// What a notice is about, from Windows' action and (for a custom event) its event id.
fn notice_of(action: CM_NOTIFY_ACTION, event: Option<windows::core::GUID>) -> Option<DeviceNotice> {
    match action {
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVE => Some(DeviceNotice::Release),
        CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED => Some(DeviceNotice::Reopen),
        CM_NOTIFY_ACTION_DEVICEREMOVEPENDING | CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE => {
            Some(DeviceNotice::Gone)
        }
        CM_NOTIFY_ACTION_DEVICECUSTOMEVENT => match event? {
            e if e == GUID_IO_VOLUME_LOCK || e == GUID_IO_VOLUME_DISMOUNT => {
                Some(DeviceNotice::Release)
            }
            e if e == GUID_IO_VOLUME_LOCK_FAILED
                || e == GUID_IO_VOLUME_UNLOCK
                || e == GUID_IO_VOLUME_DISMOUNT_FAILED =>
            {
                Some(DeviceNotice::Reopen)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The callback's own data, freed only once Windows has stopped calling it.
struct Context {
    notify: Box<dyn Fn(DeviceNotice) + Send + Sync>,
}

/// Notices for one handle; dropping it stops them (without waiting).
pub struct DeviceWatch {
    registration: HCMNOTIFICATION,
    context: *mut Context,
}

// SAFETY: the registration may be stopped from any thread, and the context is only freed after
// Windows has stopped calling back (see `unregister_thread`).
unsafe impl Send for DeviceWatch {}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        let stop = Stop {
            registration: self.registration,
            context: self.context,
        };
        // If the stopping thread is gone, the registration and its context are simply left (a
        // `Stop` frees nothing itself): Windows may still call back with the context.
        if stopper().is_none_or(|sender| sender.send(stop).is_err()) {
            log::debug!("device notices can't be stopped; leaving them");
        }
    }
}

/// Asks Windows to tell `notify` about the drive under `handle` (an open file or folder). `None`
/// if Windows can't (a network folder, say): then nothing is told.
pub fn on_device(
    handle: HANDLE,
    notify: impl Fn(DeviceNotice) + Send + Sync + 'static,
) -> Option<DeviceWatch> {
    // Start the stopping thread first, so a registration can always be stopped.
    stopper()?;
    let context = Box::into_raw(Box::new(Context {
        notify: Box::new(notify),
    }));
    let filter = CM_NOTIFY_FILTER {
        cbSize: u32::try_from(size_of::<CM_NOTIFY_FILTER>()).unwrap_or(u32::MAX),
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceHandle: CM_NOTIFY_FILTER_0_1 { hTarget: handle },
        },
        ..CM_NOTIFY_FILTER::default()
    };
    let mut registration = HCMNOTIFICATION::default();
    // SAFETY: `filter` is a filled-in filter for an open handle; `context` stays valid until the
    // registration is stopped (only `unregister_thread` frees it, after stopping it); `callback`
    // matches the signature Windows calls.
    let result = unsafe {
        CM_Register_Notification(
            &raw const filter,
            Some(context.cast_const().cast()),
            Some(callback),
            &raw mut registration,
        )
    };
    if result != CR_SUCCESS {
        log::debug!("no device notices for this folder ({})", result.0);
        // SAFETY: Windows didn't take the context, so it's still only ours.
        drop(unsafe { Box::from_raw(context) });
        return None;
    }
    Some(DeviceWatch {
        registration,
        context,
    })
}

/// Windows' call: passes the notice on. Never lets a panic out into Windows.
unsafe extern "system" fn callback(
    _registration: HCMNOTIFICATION,
    context: *const core::ffi::c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    let event = (action == CM_NOTIFY_ACTION_DEVICECUSTOMEVENT && !data.is_null()).then(|| {
        // SAFETY: for a custom event on a handle, `data` points at Windows' event data, whose
        // handle part starts with the event's id.
        unsafe { (*data).u.DeviceHandle.EventGuid }
    });
    let Some(notice) = notice_of(action, event) else {
        return 0;
    };
    // SAFETY: `context` is the `Context` given at registration, freed only after the
    // registration is stopped, which waits for this call to return.
    let context = unsafe { &*context.cast::<Context>() };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (context.notify)(notice))).is_err()
    {
        log::error!("a device notice went wrong");
    }
    // Never stands in the way: the handle has been let go of.
    0
}

/// A registration to stop, and its context to free afterwards.
struct Stop {
    registration: HCMNOTIFICATION,
    context: *mut Context,
}

// SAFETY: see `DeviceWatch`.
unsafe impl Send for Stop {}

/// The thread that stops registrations, started on first use. `None` if it couldn't start.
fn stopper() -> Option<mpsc::Sender<Stop>> {
    static STOPPER: OnceLock<Option<mpsc::Sender<Stop>>> = OnceLock::new();
    let slot = STOPPER.get_or_init(|| {
        let (sender, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("device-notices".into())
            .spawn(move || unregister_thread(&receiver))
            .inspect_err(|e| log::warn!("device notices are off: {e}"))
            .ok()?;
        Some(sender)
    });
    slot.clone()
}

/// Stops each registration it's given (waiting for a callback in progress), then frees its
/// context.
fn unregister_thread(receiver: &mpsc::Receiver<Stop>) {
    for stop in receiver {
        // SAFETY: the registration came from `CM_Register_Notification` and is stopped once.
        let result = unsafe { CM_Unregister_Notification(stop.registration) };
        if result == CR_SUCCESS {
            // SAFETY: Windows has stopped calling back, so nothing else uses the context.
            drop(unsafe { Box::from_raw(stop.context) });
        } else {
            log::debug!(
                "stopping device notices failed ({}); leaving them",
                result.0
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_actions_mean_what_they_should() {
        use DeviceNotice::{Gone, Release, Reopen};
        let custom = CM_NOTIFY_ACTION_DEVICECUSTOMEVENT;
        assert_eq!(
            notice_of(CM_NOTIFY_ACTION_DEVICEQUERYREMOVE, None),
            Some(Release)
        );
        assert_eq!(
            notice_of(CM_NOTIFY_ACTION_DEVICEQUERYREMOVEFAILED, None),
            Some(Reopen)
        );
        assert_eq!(
            notice_of(CM_NOTIFY_ACTION_DEVICEREMOVECOMPLETE, None),
            Some(Gone)
        );
        assert_eq!(
            notice_of(CM_NOTIFY_ACTION_DEVICEREMOVEPENDING, None),
            Some(Gone)
        );
        assert_eq!(notice_of(custom, Some(GUID_IO_VOLUME_LOCK)), Some(Release));
        assert_eq!(
            notice_of(custom, Some(GUID_IO_VOLUME_LOCK_FAILED)),
            Some(Reopen)
        );
        assert_eq!(notice_of(custom, Some(GUID_IO_VOLUME_UNLOCK)), Some(Reopen));
        assert_eq!(notice_of(custom, Some(windows::core::GUID::zeroed())), None);
        assert_eq!(notice_of(custom, None), None);
    }

    #[test]
    fn a_folder_on_the_system_drive_can_be_listened_to_and_let_go() {
        use std::os::windows::ffi::OsStrExt as _;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        let dir = tempfile::tempdir().expect("a temp folder");
        let wide: Vec<u16> = dir.path().as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is a null-terminated path that outlives the call.
        let handle = unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .expect("the folder opens");
        let watch = on_device(handle, |_| {}).expect("Windows takes the registration");
        drop(watch);
        // SAFETY: opened above, closed once.
        unsafe { CloseHandle(handle) }.expect("closes");
    }
}
