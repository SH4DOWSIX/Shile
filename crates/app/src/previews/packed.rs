//! Previews of archives and of the files in them (Phase 6 task 2d), through [`crate::archives::look`].
//!
//! - An archive shows what it holds.
//! - A packed file Shile shows itself (text, code, Markdown, SVG) is unpacked in memory, only as much
//!   of it as is shown.
//! - What only Windows can show (photos, videos, PDF, Office…) has to be a real file for that:
//!   [`Preview::TakenOut`] says where, and is previewed like any other. Programs never are taken
//!   out, nor anything from an archive whose password was typed: what's locked away isn't written
//!   to the disk (or into Windows' own store of thumbnails) just by moving past it.

use std::path::Path;
use std::sync::Arc;

use shile_core::archive::{self, Inside};
use shile_formats::kind::Kind;
use shile_platform::file_start;
use shile_platform::preview_handlers::{self, Shows};

use super::{Preview, reading};
use crate::archives::look::{self, Hidden};
use crate::archives::{self, password};

/// The biggest file taken out for a preview.
const TAKE_OUT_LIMIT: u64 = 100 * 1024 * 1024;

/// What the archive at `path` holds.
pub fn load_archive(path: &Path) -> Preview {
    let seen = whole(path).and_then(|at| look::contents(&at).map_err(hidden));
    match seen {
        Ok(outline) => Preview::Archive(Arc::new(outline)),
        Err(preview) => preview,
    }
}

/// The preview of the file of `len` bytes at `path`, inside an archive.
pub fn load_file(path: &Path, len: u64, kind: Kind) -> Preview {
    let at = match whole(path) {
        Ok(at) => at,
        Err(preview) => return preview,
    };
    if kind == Kind::Unknown
        && let Some(preview) = by_windows(&at, len)
    {
        return preview;
    }
    match look::read_start(&at, reading::limit(kind)) {
        Ok((bytes, whole)) => reading::show(path, kind, &bytes, whole),
        Err(why) => hidden(why),
    }
}

/// The preview of a file that Windows would show; `None` if it wouldn't.
fn by_windows(at: &Inside, len: u64) -> Option<Preview> {
    let name = at.inner.file_name()?.to_str()?;
    if archive::is_program(name) || archive::Kind::of(name).is_some() {
        return None;
    }
    match preview_handlers::shows(Path::new(name)) {
        Shows::Nothing => return None,
        // The copy would carry the archive's note, and be refused for it.
        Shows::Contents if preview_handlers::is_from_internet(&at.archive) => {
            return Some(Preview::Downloaded);
        }
        Shows::Contents | Shows::Picture => {}
    }
    if password::known(&at.archive).is_some() {
        return Some(Preview::KeptLocked);
    }
    if len > TAKE_OUT_LIMIT {
        return Some(Preview::TooBig);
    }
    Some(match look::take(at) {
        Ok(look) => Preview::TakenOut(Arc::new(look)),
        Err(why) => hidden(why),
    })
}

/// Where `path` enters its archive, if the archive can be read without downloading it.
fn whole(path: &Path) -> Result<Inside, Preview> {
    let at = archives::split(path).ok_or(Preview::NotText)?;
    match file_start::is_here(&at.archive) {
        Ok(true) => Ok(at),
        Ok(false) => Err(Preview::NotHere),
        Err(e) => Err(Preview::Failed(e)),
    }
}

fn hidden(why: Hidden) -> Preview {
    match why {
        Hidden::Locked => Preview::Locked,
        Hidden::TooLong => Preview::TooLong,
        Hidden::Failed(e) => Preview::Failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds one file, "in/a.txt" ("hello").
    const ZIP: &[u8] = include_bytes!("../archives/test.zip");

    #[test]
    fn archives_list_and_packed_text_reads() {
        let dir = tempfile::tempdir().expect("temp folder");
        let zip = dir.path().join("seen.zip");
        std::fs::write(&zip, ZIP).expect("written");
        assert!(matches!(load_archive(&zip), Preview::Archive(o) if o.files == 1));
        let text = load_file(&zip.join(r"in\a.txt"), 5, Kind::Text);
        assert!(matches!(text, Preview::Text(t) if t.lines[0] == "hello"));
        let gone = load_archive(&dir.path().join("gone.zip"));
        assert!(matches!(gone, Preview::Failed(_)));
    }

    #[test]
    fn only_what_windows_can_show_is_ever_taken_out() {
        let dir = tempfile::tempdir().expect("temp folder");
        let at = |name: &str, archive: &str| Inside {
            archive: dir.path().join(archive),
            kind: archive::Kind::Zip,
            inner: name.into(),
        };
        // (None of these archives is there: nothing may even be tried.)
        for name in ["setup.exe", "inner.zip", "x.no-such-type", "LICENSE"] {
            assert!(by_windows(&at(name, "a.zip"), 1).is_none(), "{name}");
        }
        let huge = by_windows(&at("film.mp4", "a.zip"), TAKE_OUT_LIMIT + 1);
        assert!(matches!(huge, Some(Preview::TooBig)));
        password::keep(&dir.path().join("secret.zip"), "x".to_owned());
        let locked = by_windows(&at("photo.jpg", "secret.zip"), 1);
        assert!(matches!(locked, Some(Preview::KeptLocked)));
        let downloaded = dir.path().join("web.zip");
        std::fs::write(&downloaded, ZIP).expect("written");
        let mut note = downloaded.into_os_string();
        note.push(":Zone.Identifier");
        std::fs::write(&note, "[ZoneTransfer]\r\nZoneId=3\r\n").expect("noted");
        let font = by_windows(&at("font.ttf", "web.zip"), 1);
        assert!(matches!(font, Some(Preview::Downloaded)));
    }
}
