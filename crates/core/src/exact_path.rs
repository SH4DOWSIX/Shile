//! A path exactly as Windows spells it, for messages to Shile's helper processes.
//!
//! Paths travel between Shile and its helpers (the right-click menu's, the thumbnails') as their
//! exact UTF-16 units, so a name that isn't valid Unicode arrives unchanged (PLAN.md §10, exact
//! names).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A path, exactly as Windows spells it (UTF-16 units, without a closing nul).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExactPath(pub Vec<u16>);

#[cfg(windows)]
impl ExactPath {
    pub fn new(path: &Path) -> Self {
        use std::os::windows::ffi::OsStrExt as _;
        Self(path.as_os_str().encode_wide().collect())
    }

    pub fn to_path_buf(&self) -> PathBuf {
        use std::os::windows::ffi::OsStringExt as _;
        PathBuf::from(std::ffi::OsString::from_wide(&self.0))
    }
}

#[cfg(not(windows))]
impl ExactPath {
    pub fn new(path: &Path) -> Self {
        Self(path.to_string_lossy().encode_utf16().collect())
    }

    pub fn to_path_buf(&self) -> PathBuf {
        PathBuf::from(String::from_utf16_lossy(&self.0))
    }
}
