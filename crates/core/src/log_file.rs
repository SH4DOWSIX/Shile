//! Shile's log file: warnings, errors and crashes, kept so the owner can send them when something
//! goes wrong (PLAN.md §7, "Crash log"). It lives with Shile's other files in `%APPDATA%\Shile`
//! (safety rule S10), as `shile.log`.
//!
//! - **Never grows without bound:** once the file passes [`SIZE_LIMIT`], it becomes
//!   `shile.old.log` (replacing the one before) and a fresh file starts. Only the app itself sets
//!   the log aside; its menu helper just adds lines (two processes setting it aside at once could
//!   throw the full log away). If setting it aside fails (say, the old log is open elsewhere),
//!   lines still go in, up to [`HARD_LIMIT`] times the limit.
//! - **Lines are only added**, never rewritten, so two Shile processes (the app and its menu
//!   helper) can write to it at once.
//!
//! Plain `std::fs`, no UI. Writing is I/O: the app does it on a background thread
//! (`app::logging`).

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use crate::format::LocalTime;

/// The log's file name in `%APPDATA%\Shile`.
pub const FILE_NAME: &str = "shile.log";
/// The previous log, kept once the current one is full.
pub const OLD_FILE_NAME: &str = "shile.old.log";
/// How big the log may grow before it is set aside (1 MB: thousands of lines).
pub const SIZE_LIMIT: u64 = 1024 * 1024;
/// How many times the limit the log may reach while it can't be set aside; past that, lines are
/// refused rather than filling the disk.
pub const HARD_LIMIT: u64 = 4;

/// The log file in one folder.
#[derive(Clone, Debug)]
pub struct LogFile {
    dir: PathBuf,
    limit: u64,
    sets_aside: bool,
}

impl LogFile {
    /// The log in `dir` (normally [`crate::data_folder::app_data_dir`]), set aside when full.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            limit: SIZE_LIMIT,
            sets_aside: true,
        }
    }

    /// The same log, only ever added to (for the menu helper; the app sets it aside).
    #[must_use]
    pub fn adding_only(mut self) -> Self {
        self.sets_aside = false;
        self
    }

    /// The same log with a different size limit (for tests).
    #[must_use]
    pub fn with_limit(mut self, limit: u64) -> Self {
        self.limit = limit;
        self
    }

    /// Where the log is written.
    pub fn path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    /// Where the previous log is kept.
    pub fn old_path(&self) -> PathBuf {
        self.dir.join(OLD_FILE_NAME)
    }

    /// Adds `text` to the end of the log (making the folder if needed), first setting a full log
    /// aside as the old one. Fails only if the line can't be written, or the log is past
    /// [`HARD_LIMIT`] times the limit.
    pub fn append(&self, text: &str) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path();
        let adding = text.len() as u64;
        let mut size = size_of(&path);
        if self.sets_aside && size > 0 && size.saturating_add(adding) > self.limit {
            match set_aside(&path, &self.old_path()) {
                Ok(()) => size = size_of(&path),
                // Lines keep going into the full log, up to the hard limit.
                Err(e) => log::debug!("couldn't set the full log aside: {e}"),
            }
        }
        if size > 0 && size.saturating_add(adding) > self.limit.saturating_mul(HARD_LIMIT) {
            return Err(io::Error::other(
                "the log is full and couldn't be set aside",
            ));
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        file.write_all(text.as_bytes())
    }
}

/// The log's size now (nothing yet: 0).
fn size_of(path: &Path) -> u64 {
    path.metadata().map_or(0, |m| m.len())
}

/// Moves the full log to `old`, replacing the log before it. If it's gone, there's nothing to do.
fn set_aside(path: &Path, old: &Path) -> io::Result<()> {
    match std::fs::rename(path, old) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// One log line: `2026-12-05 14:32:07  WARN  where: message`, ending in a line break. A message
/// over several lines (a crash's backtrace) keeps its lines, indented under the first.
pub fn line(
    when: Option<LocalTime>,
    second: u8,
    level: &str,
    target: &str,
    message: &str,
) -> String {
    let stamp = when.map_or_else(
        || "????-??-?? ??:??:??".to_owned(),
        |t| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{second:02}",
                t.year, t.month, t.day, t.hour, t.minute
            )
        },
    );
    let message = message.trim_end().replace('\n', "\n    ");
    format!("{stamp}  {level:<5}  {target}: {message}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when() -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 5,
            hour: 9,
            minute: 4,
        }
    }

    #[test]
    fn lines_carry_the_time_level_and_place() {
        assert_eq!(
            line(
                Some(when()),
                7,
                "WARN",
                "shile::explorer",
                "couldn't read it"
            ),
            "2026-12-05 09:04:07  WARN   shile::explorer: couldn't read it\n"
        );
        assert_eq!(
            line(None, 0, "ERROR", "gpui", "x\n"),
            "????-??-?? ??:??:??  ERROR  gpui: x\n"
        );
    }

    #[test]
    fn a_message_over_several_lines_stays_one_entry() {
        let text = line(Some(when()), 0, "ERROR", "panic", "boom\n  at a.rs:1\n");
        assert_eq!(
            text,
            "2026-12-05 09:04:00  ERROR  panic: boom\n      at a.rs:1\n"
        );
    }

    #[test]
    fn lines_are_added_and_the_folder_made() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = LogFile::in_dir(dir.path().join("Shile"));
        assert!(log.append("one\n").is_ok());
        assert!(log.append("two\n").is_ok());
        assert_eq!(
            std::fs::read_to_string(log.path()).ok().as_deref(),
            Some("one\ntwo\n")
        );
        assert!(!log.old_path().exists());
    }

    #[test]
    fn a_full_log_is_set_aside_and_only_one_old_one_kept() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = LogFile::in_dir(dir.path()).with_limit(10);
        for text in ["aaaa\n", "bbbb\n", "cccc\n", "dddd\n", "eeee\n"] {
            assert!(log.append(text).is_ok());
        }
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        assert_eq!(read(log.path()), "eeee\n");
        assert_eq!(read(log.old_path()), "cccc\ndddd\n");
    }

    #[test]
    fn the_helper_only_adds_and_stops_at_the_hard_limit() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = LogFile::in_dir(dir.path()).with_limit(10).adding_only();
        for _ in 0..8 {
            assert!(
                log.append(
                    "aaaa
"
                )
                .is_ok()
            );
        }
        assert!(
            log.append(
                "aaaa
"
            )
            .is_err(),
            "40 bytes is the hard limit"
        );
        assert!(!log.old_path().exists());
        assert_eq!(
            std::fs::metadata(log.path()).map(|m| m.len()).ok(),
            Some(40)
        );
    }

    #[test]
    fn lines_still_go_in_when_the_full_log_cant_be_set_aside() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = LogFile::in_dir(dir.path()).with_limit(10);
        // A folder where the old log goes: the full log can't be moved there.
        assert!(std::fs::create_dir(log.old_path()).is_ok());
        assert!(std::fs::write(log.old_path().join("x"), "x").is_ok());
        for _ in 0..3 {
            assert!(
                log.append(
                    "aaaa
"
                )
                .is_ok()
            );
        }
        assert_eq!(
            std::fs::read_to_string(log.path()).ok().as_deref(),
            Some(
                "aaaa
aaaa
aaaa
"
            )
        );
    }

    #[test]
    fn a_line_bigger_than_the_limit_still_goes_in() {
        let dir = tempfile::tempdir().expect("temp dir");
        let log = LogFile::in_dir(dir.path()).with_limit(4);
        assert!(log.append("a long line\n").is_ok());
        assert_eq!(
            std::fs::read_to_string(log.path()).ok().as_deref(),
            Some("a long line\n")
        );
    }
}
