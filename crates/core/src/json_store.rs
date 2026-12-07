//! Loading and saving one of Shile's own JSON files (settings, session) safely.
//!
//! - **Never a half-written file:** a save writes `<name>.json.tmp`, flushes it to disk, then
//!   swaps it in place of `<name>.json` in one step. A crash mid-save leaves the old file intact.
//! - **Never crash on a bad file:** a file that isn't a valid JSON object is moved aside to a dated
//!   backup (`<name>.corrupt-<time>.json`) and Shile starts with defaults.
//! - **Never destroy what we couldn't read:** if the file exists but can't be read (or can't be
//!   backed up), saving is switched off for the session, so the user's file is left alone.
//! - **Newest wins:** saves carry a revision number, and a slow older save can't overwrite a newer one.
//! - **Brief locks are waited out:** a read that fails (say, OneDrive or antivirus holding the
//!   file) is retried a few times before giving up.
//!
//! What goes in the file is a [`Document`]. Plain `std::fs` (portable, no Windows API calls), and
//! no UI: callers run [`JsonStore::save`] on a background thread, because the UI thread never does
//! I/O. All these files live in one documented folder ([`crate::data_folder`], safety rule S10).

use std::io::Write as _;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::data_folder::app_data_dir;

/// How many times a failing read is tried, and the pause between tries (≈ 0.3 s at most).
const READ_ATTEMPTS: u32 = 4;
const READ_RETRY_PAUSE: Duration = Duration::from_millis(100);

/// Something kept in its own JSON file.
pub trait Document: Serialize + DeserializeOwned + Default + Clone {
    /// The file's name without `.json` (also names its backups).
    const NAME: &'static str;

    /// Last changes to the copy about to be written (say, keeping a newer version's number).
    fn before_saving(&mut self) {}
}

/// What went wrong while loading, so the app can tell the user. Defaults are used in every case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadProblem {
    /// Windows didn't say where `%APPDATA%` is, so there is nowhere to keep the file this session.
    NoSettingsFolder,
    /// The file exists but couldn't be read. It was left untouched and won't be overwritten
    /// this session.
    Unreadable(String),
    /// The file wasn't valid. It was moved to `backup` (or, if that failed, left in place and
    /// saving switched off).
    Corrupt {
        /// Where the broken file was kept, if moving it worked.
        backup: Option<PathBuf>,
    },
}

/// What was loaded, and any problem met on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOutcome<T> {
    /// What to use (defaults if there was a problem or no file yet).
    pub value: T,
    /// What went wrong, if anything. A missing file (first run) is not a problem.
    pub problem: Option<LoadProblem>,
}

/// Why a save didn't happen.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Saving was switched off because the existing file couldn't be read or backed up.
    #[error("saving is switched off this session to protect the existing file")]
    Disabled,
    /// The disk refused.
    #[error("could not write the file: {0}")]
    Io(#[from] std::io::Error),
    /// The value couldn't be turned into JSON (should never happen).
    #[error("could not encode the file: {0}")]
    Encode(#[from] serde_json::Error),
}

/// One JSON file at one location. Shared between threads (`Send + Sync`).
#[derive(Debug)]
pub struct JsonStore<T> {
    path: PathBuf,
    state: Mutex<StoreState>,
    _document: PhantomData<fn() -> T>,
}

#[derive(Debug, Default)]
struct StoreState {
    /// Revision of the newest value written so far.
    last_saved: u64,
    /// False once we've found a file we must not overwrite.
    writable: bool,
}

impl<T: Document> JsonStore<T> {
    /// A store for `<name>.json` inside `dir`. Nothing is read or created until asked.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join(format!("{}.json", T::NAME)),
            state: Mutex::new(StoreState {
                last_saved: 0,
                writable: true,
            }),
            _document: PhantomData,
        }
    }

    /// The documented folder for Shile's files (see [`app_data_dir`]).
    pub fn default_dir() -> Option<PathBuf> {
        app_data_dir()
    }

    /// Full path of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file. Never fails: problems are reported in the outcome and defaults used.
    pub fn load(&self) -> LoadOutcome<T> {
        let defaults = |problem| LoadOutcome {
            value: T::default(),
            problem,
        };
        let bytes = match self.read_with_retries() {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return defaults(None),
            Err(e) => {
                log::error!("could not read {}: {e}", self.path.display());
                self.state.lock().writable = false;
                return defaults(Some(LoadProblem::Unreadable(e.to_string())));
            }
        };
        match parse(&bytes) {
            Ok(value) => LoadOutcome {
                value,
                problem: None,
            },
            Err(e) => {
                log::error!("{} is not valid ({e})", self.path.display());
                let backup = self.move_aside();
                if backup.is_none() {
                    self.state.lock().writable = false;
                }
                defaults(Some(LoadProblem::Corrupt { backup }))
            }
        }
    }

    /// Reads the file, retrying briefly if something else is holding it.
    fn read_with_retries(&self) -> std::io::Result<Vec<u8>> {
        let mut attempt = 1;
        loop {
            match std::fs::read(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound && attempt < READ_ATTEMPTS => {
                    log::warn!("reading {} failed ({e}), trying again", T::NAME);
                    attempt += 1;
                    std::thread::sleep(READ_RETRY_PAUSE);
                }
                result => return result,
            }
        }
    }

    /// Moves a broken file to an unused `<name>.corrupt-<time>.json` name next to it.
    fn move_aside(&self) -> Option<PathBuf> {
        let dir = self.path.parent()?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let name = T::NAME;
        let backup = (0..100)
            .map(|n| match n {
                0 => dir.join(format!("{name}.corrupt-{stamp}.json")),
                n => dir.join(format!("{name}.corrupt-{stamp}-{n}.json")),
            })
            .find(|candidate| !candidate.exists())?;
        match std::fs::rename(&self.path, &backup) {
            Ok(()) => {
                log::warn!("kept the broken {name} file as {}", backup.display());
                Some(backup)
            }
            Err(e) => {
                log::error!("could not back up the broken {name} file: {e}");
                None
            }
        }
    }

    /// Saves `value` as revision `revision` (a number that grows with every change). Returns
    /// `Ok(false)` without writing if a newer revision has already been saved. Does disk I/O, so
    /// call it off the UI thread.
    pub fn save(&self, revision: u64, value: &T) -> Result<bool, SaveError> {
        let mut state = self.state.lock();
        if !state.writable {
            return Err(SaveError::Disabled);
        }
        if revision <= state.last_saved {
            return Ok(false);
        }
        let mut to_write = value.clone();
        to_write.before_saving();
        let mut json = serde_json::to_string_pretty(&to_write)?;
        json.push('\n');
        self.write_atomically(json.as_bytes())?;
        state.last_saved = revision;
        Ok(true)
    }

    /// Writes a temporary file, flushes it to disk, then swaps it over the real file in one step.
    fn write_atomically(&self, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let written = (|| {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            // On Windows this is MoveFileExW with MOVEFILE_REPLACE_EXISTING: one-step replace.
            std::fs::rename(&tmp, &self.path)
        })();
        if written.is_err() {
            // Best effort: the real file is untouched either way.
            if let Err(e) = std::fs::remove_file(&tmp) {
                log::warn!("could not remove {}: {e}", tmp.display());
            }
        }
        written
    }
}

/// Reads a document from the file's bytes. The file must be UTF-8 holding a JSON object
/// (`{ … }`); anything else (including other JSON shapes, which serde would otherwise accept) is
/// corrupt. A leading byte-order mark, which Notepad and PowerShell may add, is allowed.
fn parse<T: Document>(bytes: &[u8]) -> Result<T, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("the file does not hold a JSON object".to_owned());
    }
    serde_json::from_value(value).map_err(|e| e.to_string())
}
