//! The downloaded installer of a newer Shile (Phase 7 task 7): kept in `update` in Shile's own folder,
//! run only if it's exactly the file that was published, and cleared away afterwards.
//!
//! It's checked right before it runs, and held so that nothing can change it in between. It's the
//! installer anyone can download (`installer/shile.iss`), told to show only its progress, wait for
//! this Shile to close, and open the new one. **Blocks**: call off the UI thread.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use shile_core::properties::fingerprint::sha256;
use shile_core::update::Installer;
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// In Shile's own folder; `RemoveData` in `installer/shile.iss` clears the same names.
const FOLDER: &str = "update";
const FILE: &str = "Shile Setup.exe";
/// Beside the program when the installer put it there.
const UNINSTALLER: &str = "unins000.exe";

/// The folder of the Shile at `program`, if it was installed (so its installer can update it).
pub fn installed_in(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    folder
        .join(UNINSTALLER)
        .is_file()
        .then(|| folder.to_owned())
}

/// An installer being downloaded.
pub struct Download(File);

impl Download {
    /// Starts one in Shile's folder `data`, in place of any earlier one.
    pub fn start(data: &Path) -> io::Result<Self> {
        clear(data)?;
        std::fs::create_dir_all(data.join(FOLDER))?;
        File::create_new(path(data)).map(Self)
    }

    /// Adds the next piece.
    pub fn add(&mut self, piece: &[u8]) -> io::Result<()> {
        self.0.write_all(piece)
    }
}

fn path(data: &Path) -> PathBuf {
    data.join(FOLDER).join(FILE)
}

/// Takes away a downloaded installer, and its folder if nothing else is in it.
pub fn clear(data: &Path) -> io::Result<()> {
    match std::fs::remove_file(path(data)) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match std::fs::remove_dir(data.join(FOLDER)) {
        Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Err(e),
        _ => Ok(()),
    }
}

/// Checks the downloaded file is `expected`, and holds it: while the answer is kept, nothing can
/// change or replace it.
pub fn check(data: &Path, expected: &Installer) -> io::Result<File> {
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path(data))?;
    let found = sha256(&mut file, &AtomicBool::new(false), |_| {})?;
    if file.metadata()?.len() == expected.size && found.as_deref() == Some(&expected.sha256) {
        Ok(file)
    } else {
        Err(io::Error::new(
            ErrorKind::InvalidData,
            "the download isn't the file that was published",
        ))
    }
}

/// Checks the downloaded installer once more and starts it, to update the Shile in `folder`. This
/// Shile must then close: the installer waits for that.
pub fn install(data: &Path, expected: &Installer, folder: &Path) -> io::Result<()> {
    let held = check(data, expected)?;
    Command::new(path(data)).args(arguments(folder)).spawn()?;
    drop(held);
    Ok(())
}

fn arguments(folder: &Path) -> [OsString; 4] {
    let mut dir = OsString::from("/DIR=");
    dir.push(folder);
    [
        "/SILENT".into(),
        "/NORESTART".into(),
        // Read in shile.iss: wait for Shile to close, then open the new one.
        "/SHILEUPDATE=yes".into(),
        dir,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello() -> Installer {
        Installer {
            size: 5,
            sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".to_owned(),
        }
    }

    fn download(data: &Path, contents: &[u8]) {
        let mut download = Download::start(data).expect("started");
        for piece in contents.chunks(2) {
            download.add(piece).expect("added");
        }
    }

    #[test]
    fn only_the_published_file_passes() {
        let data = tempfile::tempdir().expect("a folder");
        download(data.path(), b"hello");
        assert!(check(data.path(), &hello()).is_ok());
        for wrong in [&b"hellO"[..], b"hell", b"hello!", b""] {
            download(data.path(), wrong);
            let refused = install(data.path(), &hello(), data.path()).expect_err("refused");
            assert_eq!(refused.kind(), ErrorKind::InvalidData);
        }
        clear(data.path()).expect("cleared");
        assert!(check(data.path(), &hello()).is_err());
    }

    #[test]
    fn a_checked_file_cannot_be_changed_while_held() {
        let data = tempfile::tempdir().expect("a folder");
        download(data.path(), b"hello");
        let held = check(data.path(), &hello()).expect("the file");
        assert!(std::fs::write(path(data.path()), "other").is_err());
        assert!(std::fs::remove_file(path(data.path())).is_err());
        drop(held);
        assert!(std::fs::write(path(data.path()), "other").is_ok());
    }

    #[test]
    fn clearing_takes_only_the_installer() {
        let data = tempfile::tempdir().expect("a folder");
        clear(data.path()).expect("nothing to clear");
        download(data.path(), b"hello");
        clear(data.path()).expect("cleared");
        assert!(!data.path().join(FOLDER).exists());

        download(data.path(), b"hello");
        let other = data.path().join(FOLDER).join("mine.txt");
        std::fs::write(&other, "x").expect("written");
        clear(data.path()).expect("cleared");
        assert!(other.exists() && !path(data.path()).exists());
    }

    #[test]
    fn only_an_installed_shile_can_be_updated() {
        let dir = tempfile::tempdir().expect("a folder");
        let program = dir.path().join("shile.exe");
        assert_eq!(installed_in(&program), None);
        std::fs::write(dir.path().join(UNINSTALLER), "").expect("written");
        assert_eq!(installed_in(&program), Some(dir.path().to_owned()));
    }
}
