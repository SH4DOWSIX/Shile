//! Which of Windows' previewers (preview handlers) shows a file, read from Windows' file-type
//! settings. Runs in Shile itself, on a preview thread: it only reads settings and the file's
//! "downloaded from" note, and loads no add-on.
//!
//! - Pictures, videos and sound get no previewer here: pictures and a video's still frame come
//!   from Windows' thumbnails, and a preview never plays sound.
//! - Files **downloaded from the internet** aren't handed to a previewer. Windows' own preview
//!   pane refuses them too (since its late-2024 security fixes: a document could make its
//!   previewer contact a server and give away the sign-in), until they're unblocked.

use std::path::Path;

use windows::Win32::UI::Shell::Common::{
    PERCEIVED, PERCEIVED_TYPE_AUDIO, PERCEIVED_TYPE_IMAGE, PERCEIVED_TYPE_VIDEO,
};
use windows::Win32::UI::Shell::{
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR_SHELLEXTENSION, AssocGetPerceivedType,
    AssocQueryStringW,
};
use windows::core::{PCWSTR, PWSTR};

/// The key under a file type where Windows keeps its previewer.
const PREVIEW_HANDLER_KEY: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";

/// The key under a file type where Windows keeps what makes its thumbnails.
const THUMBNAIL_KEY: &str = "{e357fccd-a995-4576-b01f-234630154e96}";

/// What Windows can show of a type of file, from its settings alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// The file itself, in a previewer.
    Contents,
    /// A thumbnail.
    Picture,
    Nothing,
}

/// What Windows can show of files named like `name`.
pub fn shows(name: &Path) -> Shows {
    let Some(dotted) = dotted(name) else {
        return Shows::Nothing;
    };
    let media = is_media(&dotted);
    if !media && handler_of(&dotted, PREVIEW_HANDLER_KEY).is_some() {
        Shows::Contents
    } else if media || handler_of(&dotted, THUMBNAIL_KEY).is_some() {
        Shows::Picture
    } else {
        Shows::Nothing
    }
}

/// How a file can be previewed by Windows' previewers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Previewer {
    /// By the previewer with this class id (`{…}`).
    Handler(String),
    /// It has one, but the file came from the internet and isn't unblocked.
    Downloaded,
    /// None (or not one Shile uses).
    None,
}

/// The previewer for the file at `path`.
pub fn previewer_for(path: &Path) -> Previewer {
    let Some(dotted) = dotted(path) else {
        return Previewer::None;
    };
    if is_media(&dotted) {
        return Previewer::None;
    }
    let Some(handler) = handler_of(&dotted, PREVIEW_HANDLER_KEY) else {
        return Previewer::None;
    };
    if is_from_internet(path) {
        return Previewer::Downloaded;
    }
    Previewer::Handler(handler)
}

/// The ending of `path`'s name with its dot, as Windows takes it.
fn dotted(path: &Path) -> Option<Vec<u16>> {
    let extension = std::os::windows::ffi::OsStrExt::encode_wide(path.extension()?);
    Some(
        std::iter::once(u16::from(b'.'))
            .chain(extension)
            .chain([0])
            .collect(),
    )
}

/// Whether Windows counts the type as a picture, video or sound.
fn is_media(dotted: &[u16]) -> bool {
    let mut perceived = PERCEIVED::default();
    let mut flags = 0u32;
    // SAFETY: `dotted` is nul-terminated and outlives the call; the outputs are ours.
    let found = unsafe {
        AssocGetPerceivedType(
            PCWSTR(dotted.as_ptr()),
            &raw mut perceived,
            &raw mut flags,
            None,
        )
    };
    found.is_ok()
        && [
            PERCEIVED_TYPE_IMAGE,
            PERCEIVED_TYPE_VIDEO,
            PERCEIVED_TYPE_AUDIO,
        ]
        .contains(&perceived)
}

/// The class id of the type's add-on kept under `key`, if it has one.
fn handler_of(dotted: &[u16], key: &str) -> Option<String> {
    let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut buffer = [0u16; 80];
    let mut len = buffer.len() as u32;
    // SAFETY: both strings are nul-terminated and outlive the call; `len` is the buffer's size.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_NOTRUNCATE | ASSOCF_INIT_IGNOREUNKNOWN,
            ASSOCSTR_SHELLEXTENSION,
            PCWSTR(dotted.as_ptr()),
            PCWSTR(key.as_ptr()),
            Some(PWSTR(buffer.as_mut_ptr())),
            &raw mut len,
        )
    };
    if result.is_err() {
        return None;
    }
    let end = buffer.iter().position(|&u| u == 0).unwrap_or(buffer.len());
    let id = String::from_utf16_lossy(&buffer[..end]);
    id.starts_with('{').then_some(id)
}

/// Whether the file carries Windows' "downloaded from the internet" note (its `Zone.Identifier`
/// stream says the Internet or Restricted zone).
pub fn is_from_internet(path: &Path) -> bool {
    shile_core::download_note::blocked_by(&crate::file_ops::in_place::read_note(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_files_are_recognised() {
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("report.pdf");
        std::fs::write(&file, b"%PDF-1.4").expect("written");
        assert!(!is_from_internet(&file));
        let mut stream = file.clone().into_os_string();
        stream.push(":Zone.Identifier");
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=3\r\n").expect("note written");
        assert!(is_from_internet(&file));
        std::fs::write(&stream, "[ZoneTransfer]\r\nZoneId=1\r\n").expect("note written");
        assert!(!is_from_internet(&file));
    }

    #[test]
    fn windows_shows_pictures_but_not_just_anything() {
        assert_eq!(shows(Path::new("photo.JPG")), Shows::Picture);
        assert_eq!(shows(Path::new("film.mp4")), Shows::Picture);
        assert_eq!(shows(Path::new("font.ttf")), Shows::Contents);
        assert_eq!(shows(Path::new("data.no-such-type")), Shows::Nothing);
        assert_eq!(shows(Path::new("LICENSE")), Shows::Nothing);
    }

    #[test]
    fn pictures_and_files_without_a_type_get_none() {
        assert_eq!(
            previewer_for(Path::new("C:\\a\\photo.jpg")),
            Previewer::None
        );
        assert_eq!(previewer_for(Path::new("C:\\a\\song.mp3")), Previewer::None);
        assert_eq!(previewer_for(Path::new("C:\\a\\LICENSE")), Previewer::None);
        assert_eq!(
            previewer_for(Path::new("C:\\a\\x.no-such-type-here")),
            Previewer::None
        );
    }
}
