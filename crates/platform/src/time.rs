//! Converts moments to the user's local time with Windows' own time-zone rules, including
//! daylight saving as it applied on that date, so dates match what Explorer shows.
//!
//! A quick calculation (no disk or network), safe to call while drawing.

use std::time::{SystemTime, UNIX_EPOCH};

use shile_core::format::LocalTime;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    TzSpecificLocalTimeToSystemTime,
};

/// 100 ns ticks between 1601-01-01 and 1970-01-01.
const UNIX_OFFSET: u64 = 116_444_736_000_000_000;

/// The moment the local clock said `at` (and `second`), as the time zone was on that date. `None`
/// for a date that doesn't exist, or one before 1970.
pub fn from_local(at: LocalTime, second: u8) -> Option<SystemTime> {
    let local = SYSTEMTIME {
        wYear: u16::try_from(at.year).ok()?,
        wMonth: at.month.into(),
        wDay: at.day.into(),
        wHour: at.hour.into(),
        wMinute: at.minute.into(),
        wSecond: second.min(59).into(),
        ..Default::default()
    };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    // SAFETY: both calls get pointers to initialised local structures that live past the call.
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?;
        SystemTimeToFileTime(&utc, &mut ft).ok()?;
    }
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    let since = ticks.checked_sub(UNIX_OFFSET)?;
    UNIX_EPOCH.checked_add(std::time::Duration::from_micros(since / 10))
}

/// `time` in local time. `None` for times Windows can't represent (before 1601 or absurdly far
/// in the future).
pub fn local_time(time: SystemTime) -> Option<LocalTime> {
    let ticks = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => UNIX_OFFSET.checked_add(u64::try_from(after.as_nanos() / 100).ok()?)?,
        Err(before) => {
            UNIX_OFFSET.checked_sub(u64::try_from(before.duration().as_nanos() / 100).ok()?)?
        }
    };
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: both calls get pointers to initialised local structures that live past the call.
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(LocalTime {
        year: i32::from(local.wYear),
        month: u8::try_from(local.wMonth).ok()?,
        day: u8::try_from(local.wDay).ok()?,
        hour: u8::try_from(local.wHour).ok()?,
        minute: u8::try_from(local.wMinute).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn local_times_convert_back() {
        let at = LocalTime {
            year: 2026,
            month: 8,
            day: 11,
            hour: 14,
            minute: 30,
        };
        assert_eq!(from_local(at, 10).and_then(local_time), Some(at));
        assert_eq!(from_local(LocalTime { month: 13, ..at }, 0), None);
    }

    #[test]
    fn converts_real_times() {
        // 2000-06-15 12:00 UTC is the same calendar day in every time zone except the far
        // Pacific ones, so the date is checked loosely and the year exactly.
        let t = UNIX_EPOCH + Duration::from_secs(961_070_400);
        let local = local_time(t).expect("convertible");
        assert_eq!((local.year, local.month), (2000, 6));
        assert!((14..=16).contains(&local.day), "{local:?}");
        assert!(local_time(SystemTime::now()).is_some());
    }
}
