//! Turns paths into the wide-character form Windows calls expect, using the `\\?\` prefix so paths
//! longer than the old 260-character limit work.
//!
//! The prefix tells Windows to take the path literally, so it's only added to paths that are already
//! absolute and clean (no `.` or `..` parts, which Windows would then no longer resolve).

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

/// `path` as a null-terminated UTF-16 string, with the long-path prefix where it is safe to add.
pub fn wide(path: &Path) -> Vec<u16> {
    let mut text = extended(path);
    text.push(0);
    text
}

/// `path` with the long-path prefix where it is safe to add, for Rust's own file calls.
pub fn long(path: &Path) -> PathBuf {
    PathBuf::from(OsString::from_wide(&extended(path)))
}

/// The search pattern for everything inside `dir` (`dir\*`), null-terminated.
pub fn wide_pattern(dir: &Path) -> Vec<u16> {
    let mut text = extended(dir);
    if text.last() != Some(&BACKSLASH) {
        text.push(BACKSLASH);
    }
    text.push(u16::from(b'*'));
    text.push(0);
    text
}

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const DOT: u16 = b'.' as u16;

/// The path's UTF-16 units with `/` turned into `\` and the `\\?\` prefix added when safe. Works
/// on the units themselves, so a name that isn't valid Unicode passes through exactly.
fn extended(path: &Path) -> Vec<u16> {
    let text: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .map(|c| if c == SLASH { BACKSLASH } else { c })
        .collect();
    let already = starts_with(&text, r"\\?\") || starts_with(&text, r"\\.\");
    // Checked on the text: `Path::components` silently drops a `.` in the middle of a path.
    let clean = !text
        .split(|&c| c == BACKSLASH)
        .any(|part| part == [DOT] || part == [DOT, DOT]);
    if already || !clean {
        return text;
    }
    if let Some(unc) = text.strip_prefix(&[BACKSLASH, BACKSLASH][..]) {
        return units(r"\\?\UNC\")
            .into_iter()
            .chain(unc.iter().copied())
            .collect();
    }
    if is_drive_absolute(&text) {
        return units(r"\\?\").into_iter().chain(text).collect();
    }
    text
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn starts_with(text: &[u16], prefix: &str) -> bool {
    text.starts_with(&units(prefix))
}

/// `C:\…` (a drive letter, a colon and a backslash).
fn is_drive_absolute(text: &[u16]) -> bool {
    matches!(text, [letter, colon, slash, ..]
        if u8::try_from(*letter).is_ok_and(|l| l.is_ascii_alphabetic())
            && *colon == u16::from(b':')
            && *slash == BACKSLASH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(wide: &[u16]) -> String {
        String::from_utf16_lossy(wide.strip_suffix(&[0]).unwrap_or(wide))
    }

    #[test]
    fn drive_paths_get_the_long_path_prefix() {
        assert_eq!(show(&wide(Path::new(r"C:\Users\me"))), r"\\?\C:\Users\me");
        assert_eq!(show(&wide(Path::new("C:/Users/me"))), r"\\?\C:\Users\me");
        assert_eq!(show(&wide(Path::new(r"C:\"))), r"\\?\C:\");
    }

    #[test]
    fn network_paths_use_the_unc_form() {
        assert_eq!(
            show(&wide(Path::new(r"\\server\share\folder"))),
            r"\\?\UNC\server\share\folder"
        );
    }

    #[test]
    fn prefixed_relative_and_dotted_paths_are_left_alone() {
        for p in [
            r"\\?\C:\already",
            r"\\.\pipe\x",
            r"relative\path",
            r"C:\a\..\b",
            r"C:\a\.\b",
        ] {
            assert_eq!(show(&wide(Path::new(p))), p);
        }
    }

    #[test]
    fn search_patterns_add_one_separator() {
        assert_eq!(
            show(&wide_pattern(Path::new(r"C:\Users"))),
            r"\\?\C:\Users\*"
        );
        assert_eq!(show(&wide_pattern(Path::new(r"C:\"))), r"\\?\C:\*");
    }

    /// A name that isn't valid Unicode keeps its exact units, and the path still gets the prefix.
    #[test]
    fn odd_names_pass_through_exactly() {
        use std::os::windows::ffi::OsStringExt as _;
        let odd = std::ffi::OsString::from_wide(&[u16::from(b'a'), 0xD800]);
        let path = Path::new(r"C:\d").join(&odd);
        let mut expected = units(r"\\?\C:\d\a");
        expected.extend([0xD800, 0]);
        assert_eq!(wide(&path), expected);
    }

    #[test]
    fn strings_are_null_terminated() {
        assert_eq!(wide(Path::new("C:\\x")).last(), Some(&0));
        assert_eq!(wide_pattern(Path::new("C:\\x")).last(), Some(&0));
    }
}
