//! Starting Shile when the user signs in (the quiet index, task 5): a shortcut in their own Startup
//! folder, so nothing is written to the registry (S6).
//!
//! **Only a shortcut Shile made is ever touched**: one that starts Shile with [`IN_BACKGROUND`]. It's
//! taken away only if it starts this very program, and replaced only if the program it starts is
//! gone (that Shile was moved). Anything else of that name is left alone.
//!
//! Windows' own settings (Apps ▸ Startup) and Task Manager can turn such a shortcut off without
//! removing it. That's only read here: the user's choice there stands.
//!
//! All of it touches the disk: call off the UI thread.

use std::path::{Path, PathBuf};

use shile_core::FsError;
use shile_core::launch::IN_BACKGROUND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::core::{HSTRING, w};

use crate::file_ops::shortcut;
use crate::{known_folders, shell_open};

/// The shortcut's name, also what Windows' settings show (without the ending).
const NAME: &str = "Shile.lnk";

/// Whether Shile starts with Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    On,
    /// The shortcut is there, but turned off in Windows' own settings.
    OffInWindows,
}

/// Why it couldn't be changed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    /// Something Shile didn't make for this program has the shortcut's name.
    #[error("the Startup folder already has another \"Shile\"")]
    NameTaken,
    /// Windows doesn't say where the Startup folder is.
    #[error("there's no Startup folder")]
    NoFolder,
    #[error(transparent)]
    Disk(#[from] FsError),
}

/// Whether `program` starts with Windows.
pub fn state(program: &Path) -> State {
    known_folders::startup().map_or(State::Off, |folder| {
        state_in(&folder, program, off_in_windows())
    })
}

/// Has `program` start with Windows, unless Windows' settings say otherwise: see the answer.
pub fn turn_on(program: &Path) -> Result<State, Trouble> {
    let folder = known_folders::startup().ok_or(Trouble::NoFolder)?;
    add(&folder, program)?;
    Ok(state_in(&folder, program, off_in_windows()))
}

/// Stops `program` starting with Windows.
pub fn turn_off(program: &Path) -> Result<(), Trouble> {
    known_folders::startup().map_or(Ok(()), |folder| remove(&folder, program))
}

/// What has the shortcut's name.
#[derive(Debug, PartialEq, Eq)]
enum There {
    Nothing,
    /// Starts this program, made by Shile.
    Ours,
    /// Made by Shile, for a program that's gone.
    LeftOver,
    Other,
}

fn look(file: &Path, program: &Path) -> Result<There, FsError> {
    match file.symlink_metadata() {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(There::Nothing),
        Err(e) => return Err(e.into()),
    }
    let Some((target, arguments)) = shell_open::shortcut_command(file) else {
        return Ok(There::Other);
    };
    Ok(if arguments.trim() != IN_BACKGROUND {
        There::Other
    } else if same(&target, program) {
        There::Ours
    } else if matches!(target.try_exists(), Ok(false)) {
        There::LeftOver
    } else {
        There::Other
    })
}

/// Windows doesn't tell upper from lower case in paths.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn shortcut_in(folder: &Path) -> PathBuf {
    folder.join(NAME)
}

fn state_in(folder: &Path, program: &Path, off_in_windows: bool) -> State {
    match look(&shortcut_in(folder), program) {
        Ok(There::Ours) if off_in_windows => State::OffInWindows,
        Ok(There::Ours) => State::On,
        Ok(_) => State::Off,
        Err(e) => {
            log::warn!("couldn't look whether Shile starts with Windows: {e}");
            State::Off
        }
    }
}

fn add(folder: &Path, program: &Path) -> Result<(), Trouble> {
    let file = shortcut_in(folder);
    match look(&file, program)? {
        There::Ours => return Ok(()),
        There::Other => return Err(Trouble::NameTaken),
        There::LeftOver => std::fs::remove_file(&file).map_err(FsError::from)?,
        There::Nothing => {}
    }
    shell_open::com();
    match shortcut::make_with(&file, program, IN_BACKGROUND) {
        Ok(_) => Ok(()),
        // Made by another program a moment ago.
        Err(FsError::AlreadyExists) => Err(Trouble::NameTaken),
        Err(e) => Err(e.into()),
    }
}

fn remove(folder: &Path, program: &Path) -> Result<(), Trouble> {
    let file = shortcut_in(folder);
    if look(&file, program)? != There::Ours {
        return Ok(());
    }
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(FsError::from(e).into()),
        _ => Ok(()),
    }
}

/// Whether the shortcut is turned off in Windows' own settings. Only reads.
fn off_in_windows() -> bool {
    let mut data = [0u8; 64];
    let mut size = u32::try_from(data.len()).unwrap_or(0);
    // SAFETY: the names outlive the call, which writes at most `size` bytes into `data`.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"),
            &HSTRING::from(NAME),
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    // Nothing there: never turned off.
    read.is_ok() && says_off(data.get(..size as usize).unwrap_or_default())
}

/// How Windows writes it down: the first byte is odd while it's off (the rest is since when).
fn says_off(data: &[u8]) -> bool {
    data.first().is_some_and(|first| first & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend Startup folder (never the user's) and a pretend program.
    fn pretend() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("a temp folder");
        let startup = dir.path().join("Startup");
        std::fs::create_dir(&startup).expect("a folder");
        let program = dir.path().join("Shile ö").join("shile.exe");
        std::fs::create_dir(program.parent().expect("a parent")).expect("a folder");
        std::fs::write(&program, "").expect("a file");
        (dir, startup, program)
    }

    #[test]
    fn on_and_off_leaves_nothing_behind() {
        let (_dir, startup, program) = pretend();
        assert_eq!(state_in(&startup, &program, false), State::Off);
        remove(&startup, &program).expect("nothing to do");

        add(&startup, &program).expect("on");
        add(&startup, &program).expect("on already");
        let (target, arguments) =
            shell_open::shortcut_command(&startup.join(NAME)).expect("a shortcut");
        assert!(same(&target, &program), "{target:?}");
        assert_eq!(arguments, IN_BACKGROUND);
        assert_eq!(state_in(&startup, &program, false), State::On);
        assert_eq!(state_in(&startup, &program, true), State::OffInWindows);

        remove(&startup, &program).expect("off");
        assert_eq!(state_in(&startup, &program, false), State::Off);
        assert_eq!(std::fs::read_dir(&startup).expect("listed").count(), 0);
    }

    #[test]
    fn what_shile_didnt_make_is_left_alone() {
        let (_dir, startup, program) = pretend();
        let file = startup.join(NAME);
        let unchanged = |what: &str| {
            let before = std::fs::read(&file).expect("there");
            assert_eq!(state_in(&startup, &program, false), State::Off, "{what}");
            assert_eq!(add(&startup, &program), Err(Trouble::NameTaken), "{what}");
            remove(&startup, &program).expect("left alone");
            assert_eq!(std::fs::read(&file).expect("there"), before, "{what}");
        };
        std::fs::write(&file, "not a shortcut").expect("a file");
        unchanged("another file");

        std::fs::remove_file(&file).expect("removed");
        shell_open::com();
        shortcut::make(&file, &program).expect("a shortcut");
        unchanged("the user's own shortcut to this program");

        std::fs::remove_file(&file).expect("removed");
        let other = program.with_file_name("other.exe");
        std::fs::write(&other, "").expect("a file");
        shortcut::make_with(&file, &other, IN_BACKGROUND).expect("a shortcut");
        unchanged("another Shile's");

        // That one has gone: its shortcut did nothing any more.
        std::fs::remove_file(&other).expect("removed");
        remove(&startup, &program).expect("not this program's");
        assert!(file.exists());
        add(&startup, &program).expect("replaced");
        assert_eq!(state_in(&startup, &program, false), State::On);
    }

    #[test]
    fn a_startup_folder_that_isnt_there_is_said() {
        let (dir, _, program) = pretend();
        let missing = dir.path().join("missing");
        assert_eq!(state_in(&missing, &program, false), State::Off);
        assert!(matches!(add(&missing, &program), Err(Trouble::Disk(_))));
        remove(&missing, &program).expect("nothing to do");
    }

    #[test]
    fn windows_own_switch_is_read() {
        assert!(!says_off(&[]));
        assert!(!says_off(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!says_off(&[6, 0, 0, 0]));
        assert!(says_off(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(says_off(&[7, 0, 0, 0]));
    }
}
