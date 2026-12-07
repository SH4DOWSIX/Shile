//! When a used menu helper may quit.
//!
//! A menu entry can leave work running in the helper after it returns: a Properties window, a
//! "Send to compressed folder" with its progress window, an add-on's own thread. Explorer lets
//! add-ons say so by holding its "process reference" (`SHGetInstanceExplorer`); the helper offers
//! the same ([`Lifetime`]). It quits once nothing of its own shows on screen for a moment and no
//! add-on holds the reference, or after a minute with nothing showing even if one forgot to let
//! go (so a careless add-on can't leave helpers piling up).

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{IAgileObject, IAgileObject_Impl};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::SHSetInstanceExplorer;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, IUnknown, Interface as _, implement};

/// At least this long after the entry ran, before quitting.
const AT_LEAST: Duration = Duration::from_secs(2);
/// Nothing on screen for this long first.
const QUIET: Duration = Duration::from_secs(2);
/// Nothing on screen for this long and the reference is ignored.
const FORGOTTEN: Duration = Duration::from_secs(60);

/// The object add-ons hold to keep the helper running. It does nothing else.
#[implement(IAgileObject)]
struct ProcessReference;

impl IAgileObject_Impl for ProcessReference_Impl {}

/// The helper's process reference, offered to add-ons as Explorer offers its own.
pub(super) struct Lifetime {
    reference: IUnknown,
    /// How many holders it had when offered (the helper's own).
    baseline: u32,
}

impl Lifetime {
    /// Offers the reference. Call once, on the helper's main thread, before any menu is made.
    pub(super) fn offer() -> Self {
        let reference: IUnknown = ProcessReference.into();
        // SAFETY: hands Windows a live object; it keeps its own count of holders.
        unsafe { SHSetInstanceExplorer(&reference) };
        let mut lifetime = Self {
            reference,
            baseline: 0,
        };
        lifetime.baseline = lifetime.holders();
        lifetime
    }

    /// How many hold the reference now.
    fn holders(&self) -> u32 {
        let raw = self.reference.as_raw();
        let table = self.reference.vtable();
        // SAFETY: one more hold taken and given back at once on a live object; giving it back
        // answers with the count as it was before.
        unsafe {
            (table.AddRef)(raw);
            (table.Release)(raw)
        }
    }

    /// Whether an add-on still holds it.
    fn held(&self) -> bool {
        self.holders() > self.baseline
    }
}

/// Decides, tick by tick, when a used helper may quit.
pub(super) struct Linger {
    since: Instant,
    /// Since when nothing of the helper's has been on screen.
    quiet_since: Option<Instant>,
}

impl Linger {
    pub(super) fn start() -> Self {
        Self {
            since: Instant::now(),
            quiet_since: None,
        }
    }

    /// Checks again; `true` once the helper may quit. `own` is its hidden window (not counted).
    pub(super) fn may_quit(&mut self, lifetime: &Lifetime, own: HWND) -> bool {
        let now = Instant::now();
        if shows_windows(own) {
            self.quiet_since = None;
            return false;
        }
        let quiet = now - *self.quiet_since.get_or_insert(now);
        decide(now - self.since, quiet, lifetime.held())
    }
}

/// Whether to quit, `ran` after the entry ran, with nothing on screen for `quiet`, and `held`
/// telling whether an add-on holds the reference.
fn decide(ran: Duration, quiet: Duration, held: bool) -> bool {
    ran >= AT_LEAST && quiet >= QUIET && (!held || quiet >= FORGOTTEN)
}

/// Whether any window of this process other than `own` is on screen.
fn shows_windows(own: HWND) -> bool {
    struct Search {
        process: u32,
        own: HWND,
        found: bool,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the `Search` below, alive and not otherwise touched during the call.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut process = 0;
        // SAFETY: a window handle from Windows' own list; `process` is a local it writes.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
        let ours = process == search.process && window != search.own;
        // SAFETY: plain call on a window handle from Windows' own list.
        if ours && unsafe { IsWindowVisible(window) }.as_bool() {
            search.found = true;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        // SAFETY: plain call.
        process: unsafe { GetCurrentProcessId() },
        own,
        found: false,
    };
    // SAFETY: `each` only reads windows and writes `search`, which outlives the call. Stopping
    // early makes the call report an error, which means nothing here.
    let _stopped_early =
        unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) }.is_err();
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn a_used_helper_quits_once_its_work_is_done() {
        // Too soon after the entry ran, or something showed a moment ago.
        assert!(!decide(S(1), S(1), false));
        assert!(!decide(S(10), S(1), false));
        // Nothing showing, nobody holding it.
        assert!(decide(S(3), S(2), false));
        // An add-on holds it: it stays, until nothing has shown for a minute.
        assert!(!decide(S(30), S(30), true));
        assert!(decide(S(61), S(60), true));
    }

    #[test]
    fn the_process_reference_counts_its_holders() {
        let lifetime = Lifetime {
            reference: ProcessReference.into(),
            baseline: 1,
        };
        assert!(!lifetime.held());
        let holder = lifetime.reference.clone();
        assert!(lifetime.held());
        drop(holder);
        assert!(!lifetime.held());
    }
}
