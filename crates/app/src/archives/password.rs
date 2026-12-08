//! Passwords for locked archives. A password typed is kept in memory until Shile closes, so it's
//! asked for once per archive; it's never saved or logged. Staying in the background counts as closing
//! ([`forget_all`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

use super::key;

/// The passwords typed, by archive.
static KNOWN: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);
/// Archives whose very list of files is locked.
static LOCKED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
/// How many passwords were typed.
static TYPED: AtomicU64 = AtomicU64::new(0);

/// The password typed for `archive`.
pub fn known(archive: &Path) -> Option<String> {
    KNOWN.lock().as_ref()?.get(&key(archive)).cloned()
}

/// Keeps the password typed for `archive`, in place of any before.
pub fn keep(archive: &Path, password: String) {
    KNOWN
        .lock()
        .get_or_insert_default()
        .insert(key(archive), password);
    TYPED.fetch_add(1, Ordering::Relaxed);
}

/// Forgets every password: Shile's last window has closed, and nothing is being unpacked.
pub fn forget_all() {
    KNOWN.lock().take();
}

/// How many passwords have been typed so far: a preview made before the last one may have been
/// locked then, and not be now.
pub fn typed() -> u64 {
    TYPED.load(Ordering::Relaxed)
}

/// Notes that `archive` can't even be listed without its password.
pub(super) fn note_locked(archive: &Path) {
    LOCKED.lock().get_or_insert_default().insert(key(archive));
}

/// Whether `archive` was found to need its password to be listed. Doesn't touch the disk.
pub fn list_is_locked(archive: &Path) -> bool {
    LOCKED
        .lock()
        .as_ref()
        .is_some_and(|locked| locked.contains(&key(archive)))
}
