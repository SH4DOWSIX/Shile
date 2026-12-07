//! What a preview helper thread does with one request: read the file (or list the folder) and
//! turn it into a [`Preview`] ready to draw. Never runs on the UI thread.

use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use gpui::{RenderImage, SharedString};
use shile_core::Fs as _;
use shile_formats::highlight::{self, Budget, Language};
use shile_formats::kind::Kind;
use shile_formats::{svg, text};
use shile_platform::file_start::{self, Start};
use shile_platform::preview_handlers::{self, Previewer};

use super::{FolderSummary, Preview, Subject, TextPreview, packed};
use crate::archives::BrowseFs;

/// How much of a file known to be text is read.
const TEXT_LIMIT: usize = 256 * 1024;
/// How much of a file of unknown kind is read to see whether it's text.
const SNIFF_LIMIT: usize = 64 * 1024;
/// How much of a Markdown file is read.
const MARKDOWN_LIMIT: usize = 512 * 1024;
/// The biggest SVG drawn (it has to be read whole).
const SVG_LIMIT: usize = 8 * 1024 * 1024;
/// SVGs are drawn this many pixels on their longer side (sharp in the pane at twice the size).
const SVG_SIDE: u32 = 640;
/// A folder summary stops counting after this many items.
pub(super) const FOLDER_COUNT_LIMIT: u64 = 100_000;

/// Makes the preview of `subject`.
pub fn load(subject: &Subject) -> Preview {
    match subject {
        Subject::File { stamp, kind } => load_file(&stamp.path, *kind),
        Subject::Archive { stamp, .. } => packed::load_archive(&stamp.path),
        Subject::Packed { stamp, kind, .. } => packed::load_file(&stamp.path, stamp.len, *kind),
        Subject::Folder {
            path, visibility, ..
        } => summarise_folder(path, visibility),
    }
}

fn load_file(path: &Path, kind: Kind) -> Preview {
    // Formats Shile doesn't read itself: Windows' own previewer, if the type has one.
    if kind == Kind::Unknown {
        match preview_handlers::previewer_for(path) {
            Previewer::Handler(id) => {
                return match file_start::is_here(path) {
                    Ok(true) => Preview::Handler(id.into()),
                    // A previewer would download it.
                    Ok(false) => Preview::NotHere,
                    Err(e) => Preview::Failed(e),
                };
            }
            Previewer::Downloaded => return Preview::Downloaded,
            Previewer::None => {}
        }
    }
    match file_start::read_start(path, limit(kind)) {
        Ok(Start::Read { bytes, whole }) => show(path, kind, &bytes, whole),
        Ok(Start::NotHere) => Preview::NotHere,
        Err(e) => Preview::Failed(e),
    }
}

/// How much of a file of `kind` is read.
pub(super) fn limit(kind: Kind) -> usize {
    match kind {
        Kind::Markdown => MARKDOWN_LIMIT,
        Kind::Svg => SVG_LIMIT,
        Kind::Text => TEXT_LIMIT,
        Kind::Unknown => SNIFF_LIMIT,
    }
}

/// The preview of the file at `path` from its first `bytes` (`whole`: that's all of it).
pub(super) fn show(path: &Path, kind: Kind, bytes: &[u8], whole: bool) -> Preview {
    match kind {
        Kind::Svg if !whole => Preview::TooBig,
        Kind::Svg => match svg::render(bytes, SVG_SIDE) {
            Ok(picture) => to_image(picture).map_or(Preview::NotText, Preview::Picture),
            Err(_) => Preview::NotText,
        },
        Kind::Markdown => match text::decode(bytes, whole) {
            Some(sample) => {
                // Code blocks are coloured while the Markdown is drawn: get their grammars ready.
                highlight::warm_up_code_blocks(&sample.text);
                Preview::Markdown {
                    source: sample.text.into(),
                    cut: sample.cut,
                }
            }
            None => Preview::NotText,
        },
        Kind::Text | Kind::Unknown => match text::decode(bytes, whole) {
            Some(sample) => Preview::Text(Arc::new(text_preview(path, &sample))),
            None => Preview::NotText,
        },
    }
}

/// Text split into lines, coloured if its language is known.
fn text_preview(path: &Path, sample: &text::TextSample) -> TextPreview {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let first_line = sample.lines().next().unwrap_or_default();
    let language = Language::for_file(&name, first_line);
    let spans = language
        .map(|l| highlight::highlight_lines(l, &sample.text, Budget::PREVIEW))
        .unwrap_or_default();
    let lines: Vec<SharedString> = if sample.text.is_empty() {
        Vec::new()
    } else {
        sample
            .lines()
            .map(|l| SharedString::from(l.to_owned()))
            .collect()
    };
    TextPreview {
        lines: lines.into(),
        spans: spans.into(),
        language: language.map(Language::name),
        cut: sample.cut,
    }
}

/// An SVG drawing as an image GPUI can draw (both use blue-green-red-alpha order).
fn to_image(picture: svg::Picture) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(picture.width, picture.height, picture.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Counts what's directly inside a folder (what the list would show there) and adds up its
/// files' sizes.
fn summarise_folder(path: &Path, visibility: &shile_core::Visibility) -> Preview {
    let mut summary = FolderSummary::default();
    let read = BrowseFs.read_dir_batched(path, 1024, &mut |batch| {
        for entry in batch.iter().filter(|e| visibility.shows(e)) {
            if entry.opens_as_folder() {
                summary.folders += 1;
            } else {
                summary.files += 1;
                summary.file_bytes += entry.size;
            }
        }
        if summary.folders + summary.files >= FOLDER_COUNT_LIMIT {
            summary.more = true;
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    match read {
        Ok(()) => Preview::Folder(summary),
        Err(e) => Preview::Failed(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shile_core::thumbnails::FileStamp;
    use shile_core::{FsError, Visibility};

    fn file(path: &Path) -> Subject {
        Subject::File {
            stamp: FileStamp {
                path: path.to_path_buf(),
                modified: None,
                len: 0,
                online_only: false,
            },
            kind: Kind::of(&path.to_string_lossy()),
        }
    }

    #[test]
    fn code_is_split_into_coloured_lines() {
        let dir = tempfile::tempdir().expect("temp folder");
        let path = dir.path().join("main.rs");
        std::fs::write(&path, "fn main() {\r\n}\r\n").expect("written");
        let Preview::Text(text) = load(&file(&path)) else {
            panic!("not text");
        };
        assert_eq!(&*text.lines, ["fn main() {", "}"]);
        assert_eq!(text.language, Some("Rust"));
        assert!(!text.spans[0].is_empty());
        assert!(!text.cut);
    }

    #[test]
    fn unknown_files_are_shown_as_text_only_if_they_are() {
        let dir = tempfile::tempdir().expect("temp folder");
        let licence = dir.path().join("LICENSE");
        std::fs::write(&licence, "Permission is hereby granted").expect("written");
        assert!(matches!(load(&file(&licence)), Preview::Text(t) if t.language.is_none()));
        let program = dir.path().join("tool.bin");
        std::fs::write(&program, b"MZ\x90\x00\x03\x00\x00\x00").expect("written");
        assert!(matches!(load(&file(&program)), Preview::NotText));
    }

    #[test]
    fn empty_files_have_no_lines() {
        let dir = tempfile::tempdir().expect("temp folder");
        let path = dir.path().join("empty.txt");
        std::fs::write(&path, "").expect("written");
        assert!(matches!(load(&file(&path)), Preview::Text(t) if t.lines.is_empty()));
    }

    #[test]
    fn markdown_and_svg_get_their_own_previews() {
        let dir = tempfile::tempdir().expect("temp folder");
        let md = dir.path().join("README.md");
        std::fs::write(&md, "# Title\n\nSome *text*.\n").expect("written");
        assert!(
            matches!(load(&file(&md)), Preview::Markdown { source, cut: false } if source.starts_with("# Title"))
        );
        let svg = dir.path().join("logo.svg");
        std::fs::write(
            &svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="5"><rect width="10" height="5"/></svg>"#,
        )
        .expect("written");
        let Preview::Picture(image) = load(&file(&svg)) else {
            panic!("not drawn");
        };
        let size = image.size(0);
        assert_eq!(
            (size.width.0, size.height.0),
            (SVG_SIDE as i32, SVG_SIDE as i32 / 2)
        );
    }

    #[test]
    fn missing_files_say_so() {
        let dir = tempfile::tempdir().expect("temp folder");
        assert!(matches!(
            load(&file(&dir.path().join("gone.txt"))),
            Preview::Failed(FsError::NotFound)
        ));
    }

    #[test]
    fn folders_are_counted_as_the_list_would_show_them() {
        let dir = tempfile::tempdir().expect("temp folder");
        std::fs::create_dir(dir.path().join("sub")).expect("made");
        std::fs::write(dir.path().join("a.txt"), b"12345").expect("written");
        std::fs::write(dir.path().join("b.txt"), b"123").expect("written");
        let subject = Subject::Folder {
            path: dir.path().to_path_buf(),
            modified: None,
            visibility: Visibility::default(),
        };
        let Preview::Folder(summary) = load(&subject) else {
            panic!("not counted");
        };
        assert_eq!(
            summary,
            FolderSummary {
                folders: 1,
                files: 2,
                file_bytes: 8,
                more: false
            }
        );
    }
}
