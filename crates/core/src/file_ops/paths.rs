//! Comparing paths the way Windows does: letter case ignored, `/` and `\` alike, a trailing
//! separator ignored. A name that isn't valid Unicode is compared by its exact code units, so it
//! never matches the lookalike that's shown the same way.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// One name or path part, ready to compare (as a map key, say).
pub fn part(text: &OsStr) -> OsString {
    text.to_str()
        .map_or_else(|| text.to_os_string(), |t| t.to_lowercase().into())
}

fn parts(path: &Path) -> Vec<OsString> {
    path.components().map(|c| part(c.as_os_str())).collect()
}

/// A whole path, ready to compare (two paths have the same key exactly when [`same`] says they
/// lead to the same place): for sets of paths.
pub fn key(path: &Path) -> Vec<OsString> {
    parts(path)
}

/// Whether two names are the same name to Windows ("Report.PDF" and "report.pdf" are).
pub fn same_name(a: &OsStr, b: &OsStr) -> bool {
    part(a) == part(b)
}

/// Whether two paths lead to the same place.
pub fn same(a: &Path, b: &Path) -> bool {
    parts(a) == parts(b)
}

/// Whether `inner` is `outer` itself or anywhere inside it.
pub fn is_within(inner: &Path, outer: &Path) -> bool {
    let (inner, outer) = (parts(inner), parts(outer));
    inner.len() >= outer.len() && inner[..outer.len()] == outer[..]
}

/// Whether `path` is somewhere inside one of `folders` (as [`key`]s), not one of them itself. Quick
/// however many there are.
pub fn inside_any(path: &Path, folders: &HashSet<Vec<OsString>>) -> bool {
    if folders.is_empty() {
        return false;
    }
    let mut above = parts(path);
    while above.pop().is_some() {
        if folders.contains(&above) {
            return true;
        }
    }
    false
}

/// `path` (at or inside `from`) as it is now that `from` is at `to`.
pub fn rebased(path: &Path, from: &Path, to: &Path) -> PathBuf {
    // Counted in components, as the two may differ in letter case (and so in length).
    let rest: PathBuf = path.components().skip(from.components().count()).collect();
    if rest.as_os_str().is_empty() {
        return to.to_path_buf();
    }
    to.join(rest)
}

/// The innermost folder all of `folders` are at or inside, if there's one.
pub fn common<'p>(folders: impl IntoIterator<Item = &'p Path>) -> Option<&'p Path> {
    let mut folders = folders.into_iter();
    let first = folders.next()?;
    folders
        .try_fold(first, |common, folder| {
            common.ancestors().find(|above| is_within(folder, above))
        })
        .filter(|common| !common.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_separators_are_ignored() {
        assert!(same(
            Path::new(r"C:\Data\A.txt"),
            Path::new("c:/data/a.TXT")
        ));
        assert!(same(Path::new(r"C:\Data\"), Path::new(r"C:\Data")));
        assert!(!same(Path::new(r"C:\Data\a"), Path::new(r"C:\Data\b")));
        assert!(same_name(
            OsStr::new("Report.PDF"),
            OsStr::new("report.pdf")
        ));
    }

    #[test]
    fn the_common_folder_holds_them_all() {
        let common = |folders: &[&'static str]| common(folders.iter().map(|f| Path::new(*f)));
        let below = [r"E:\b\sub\x", r"e:\B\sub", r"E:\b\submarine"];
        assert_eq!(common(&below), Some(Path::new(r"E:\b")));
        assert_eq!(common(&below[..1]), Some(Path::new(below[0])));
        assert_eq!(common(&[r"C:\a", r"E:\a"]), None);
        assert_eq!(common(&[]), None);
    }

    #[test]
    fn within_means_itself_or_below() {
        let outer = Path::new(r"C:\Photos");
        assert!(is_within(Path::new(r"C:\Photos"), outer));
        assert!(is_within(Path::new(r"c:\photos\2024\x.jpg"), outer));
        assert!(!is_within(Path::new(r"C:\Photos 2"), outer));
        assert!(!is_within(Path::new(r"C:\"), outer));
    }

    #[test]
    fn inside_any_means_below_one_of_them() {
        let folders = [r"C:\Photos", r"D:\"].map(|f| key(Path::new(f)));
        let folders = HashSet::from(folders);
        let inside = |path: &str| inside_any(Path::new(path), &folders);
        assert!(inside(r"c:\photos\2024\x.jpg"));
        assert!(inside(r"D:\x"));
        assert!(!inside(r"C:\Photos"));
        assert!(!inside(r"C:\Photos 2\x"));
        assert!(!inside_any(Path::new(r"C:\x"), &HashSet::new()));
    }

    #[cfg(windows)]
    #[test]
    fn odd_names_match_only_themselves() {
        use std::os::windows::ffi::OsStringExt;
        let odd = OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        assert!(same_name(&odd, &odd));
        assert!(!same_name(&odd, OsStr::new("a\u{FFFD}")));
    }
}
