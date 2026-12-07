//! Archives (zip, 7z, tar) shown as if they were folders (Phase 6 task 2; owner's pick Z1).
//!
//! A place inside an archive is an ordinary path that goes on past the archive's own name:
//! `C:\Downloads\Holiday.zip\Photos`. History, breadcrumbs, Up and remembered sort orders all work on
//! it unchanged, and because Windows knows no such path, nothing can ever be written there.
//!
//! - [`Kind`]: which archives Shile opens, by name.
//! - [`split`]: where in a path the archive ends and the place inside it starts.
//! - [`outline`]: its contents as one indented list, for a preview.
//! - [`packing`]: making one: its name, and everything that goes into it.
//! - [`picking`]: which items to extract, and where each goes.
//! - [`tree`]: an archive's flat list of items as folders, under names Windows can hold.

pub mod outline;
pub mod packing;
pub mod picking;
pub mod tree;

#[cfg(test)]
mod packing_tests;
#[cfg(test)]
mod picking_tests;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

pub use outline::Outline;
pub use tree::{Item, Tree};

/// The archives Shile opens itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Zip,
    SevenZip,
    Tar,
    TarGz,
}

/// `name` without the ending that says it's an archive ("Holiday.tar.gz" is "Holiday"): what a
/// folder made for its contents is called.
pub fn stem(name: &str) -> &str {
    let lower = name.to_ascii_lowercase();
    let ending = ENDINGS
        .iter()
        .map(|(ending, _)| *ending)
        .find(|ending| name.len() > ending.len() && lower.ends_with(ending));
    // Windows takes no name ending in a space or a dot.
    let stem = name[..name.len() - ending.map_or(0, str::len)].trim_end_matches([' ', '.']);
    if stem.is_empty() { name } else { stem }
}

/// Whether a file called `name` is a program, a script or something else that does things when
/// opened, rather than a document. Taken out of an archive alone it would miss the files packed beside
/// it, so Shile asks to extract it first (and one hiding in a download isn't started by a slip).
pub fn is_program(name: &str) -> bool {
    const ENDINGS: [&str; 35] = [
        "appinstaller",
        "application",
        "appref-ms",
        "appx",
        "bat",
        "chm",
        "cmd",
        "com",
        "cpl",
        "exe",
        "hta",
        "inf",
        "jar",
        "js",
        "jse",
        "lnk",
        "msc",
        "msi",
        "msix",
        "msixbundle",
        "msp",
        "mst",
        "pif",
        "ps1",
        "psm1",
        "py",
        "pyw",
        "reg",
        "scf",
        "scr",
        "url",
        "vbe",
        "vbs",
        "wsf",
        "wsh",
    ];
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The endings of the archives Shile opens.
const ENDINGS: [(&str, Kind); 5] = [
    (".zip", Kind::Zip),
    (".7z", Kind::SevenZip),
    (".tar", Kind::Tar),
    (".tar.gz", Kind::TarGz),
    (".tgz", Kind::TarGz),
];

impl Kind {
    /// The kind of archive a file called `name` is, going by its ending.
    pub fn of(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        ENDINGS
            .iter()
            .find(|(ending, _)| name.len() > ending.len() && name.ends_with(ending))
            .map(|(_, kind)| *kind)
    }
}

/// A path that leads into an archive (or is one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inside {
    /// The archive file.
    pub archive: PathBuf,
    pub kind: Kind,
    /// The place inside it: empty at its top.
    pub inner: PathBuf,
}

/// Splits `path` at the first part named like an archive. A real folder can be called "old.zip"
/// too: `is_folder` says which paths are known to be one, and those are passed over. Never touches
/// the disk.
pub fn split(path: &Path, is_folder: &dyn Fn(&Path) -> bool) -> Option<Inside> {
    let mut archive = PathBuf::new();
    let mut parts = path.components();
    while let Some(part) = parts.next() {
        archive.push(part);
        if let std::path::Component::Normal(name) = part
            && let Some(kind) = name.to_str().and_then(Kind::of)
            && !is_folder(&archive)
        {
            return Some(Inside {
                archive,
                kind,
                inner: parts.as_path().to_path_buf(),
            });
        }
    }
    None
}
