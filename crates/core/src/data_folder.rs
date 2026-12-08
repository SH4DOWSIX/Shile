//! Where Shile keeps its own files (safety rule S10): one folder, `%APPDATA%\Shile`.
//!
//! **Portable Shile** (Phase 7 task 6) is the same program with a folder called [`PORTABLE`] beside
//! it: everything is kept in there instead, so it moves along with the program. Only the folder
//! decides; Shile never makes it itself. `installer/package.ps1` puts it in the portable version.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The folder beside `shile.exe` that makes it a portable Shile, and holds its files.
pub const PORTABLE: &str = "Shile data";

/// Looked up once: a folder appearing while Shile runs mustn't split its files over two places.
static FOLDER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let program = std::env::current_exe().ok();
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    choose(program.as_deref(), appdata.as_deref())
});

/// The folder for all of Shile's files. `None` if Windows doesn't say where `%APPDATA%` is. The
/// first call asks the disk (logging does it, before there's a window).
pub fn app_data_dir() -> Option<PathBuf> {
    FOLDER.clone()
}

/// Whether this is a portable Shile.
pub fn is_portable() -> bool {
    // `%APPDATA%\Shile` can't have that name.
    FOLDER
        .as_deref()
        .is_some_and(|folder| folder.ends_with(PORTABLE))
}

fn choose(program: Option<&Path>, appdata: Option<&Path>) -> Option<PathBuf> {
    program
        .and_then(Path::parent)
        .map(|folder| folder.join(PORTABLE))
        .filter(|folder| folder.is_dir())
        .or_else(|| Some(appdata?.join("Shile")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_data_folder_beside_the_program_makes_it_portable() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let program = dir.path().join("shile.exe");
        let appdata = Path::new("roaming");
        let usual = Some(appdata.join("Shile"));
        assert_eq!(choose(Some(&program), Some(appdata)), usual);
        assert_eq!(choose(None, Some(appdata)), usual);
        assert_eq!(choose(Some(&program), None), None);

        // Only a folder counts, not a file of that name.
        let data = dir.path().join(PORTABLE);
        std::fs::write(&data, "").expect("a file");
        assert_eq!(choose(Some(&program), Some(appdata)), usual);
        std::fs::remove_file(&data).expect("removed");
        std::fs::create_dir(&data).expect("a folder");
        assert_eq!(choose(Some(&program), Some(appdata)), Some(data.clone()));
        assert_eq!(choose(Some(&program), None), Some(data));
    }
}
