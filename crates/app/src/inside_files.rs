//! Looking for `content:` words inside one file (Phase 5 task 6): picks the reader (crate
//! `formats`) for the file and feeds what it reads to the finder
//! ([`shile_core::search::inside`]).
//!
//! Files are only ever opened for reading, never blocking other programs, and not at all when
//! their contents aren't on this computer (reading would download them; S7). Each kind has a size
//! it's read up to, and reading gives up after [`TIME_LIMIT`]. PDFs are read in a helper process:
//! [`look_in_pdf`] runs there, [`look`] in Shile.

use std::io::Read as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use shile_core::search::inside::{Finder, Join, Looked, ReadAs};
use shile_formats::content::{Outcome, Piece, Taker, office, pdf, text};
use shile_platform::{file_start, pdf_helper};

/// The biggest files read: text a little at a time, Office files part by part, a PDF whole in the
/// helper's memory.
const MAX_TEXT: u64 = 512 * 1024 * 1024;
const MAX_OFFICE: u64 = 256 * 1024 * 1024;
const MAX_PDF: u64 = 256 * 1024 * 1024;
/// Reading one file gives up after this long.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// Looks for `words` in the file at `path` (a PDF: by asking a helper). Returns early, whatever
/// the answer, once `stop` is set.
pub fn look(path: &Path, kind: ReadAs, words: &[String], stop: &AtomicBool) -> Looked {
    match kind {
        ReadAs::Pdf => pdf_helper::look(path, words, stop),
        ReadAs::Text => look_with(path, words, stop, MAX_TEXT, |mut file, taker| {
            text::read(&mut file, taker)
        }),
        ReadAs::Office => look_with(path, words, stop, MAX_OFFICE, office::read),
    }
}

/// Looks for `words` in the PDF at `path`, here: only for the helper process.
pub fn look_in_pdf(path: &Path, words: &[String]) -> Looked {
    let never = AtomicBool::new(false);
    look_with(path, words, &never, MAX_PDF, |file, taker| {
        let mut bytes = Vec::new();
        match file.take(MAX_PDF).read_to_end(&mut bytes) {
            Ok(_) => pdf::read(&bytes, taker),
            Err(_) => Outcome::Unreadable,
        }
    })
}

/// Opens the file (if it's here and not over `biggest`) and looks for `words` in what `read`
/// makes of it.
fn look_with(
    path: &Path,
    words: &[String],
    stop: &AtomicBool,
    biggest: u64,
    read: impl FnOnce(std::fs::File, &mut Taker<'_>) -> Outcome,
) -> Looked {
    let file = match file_start::open_whole(path) {
        Ok(Some(file)) => file,
        Ok(None) => return Looked::Skipped,
        Err(e) => {
            log::debug!("{} not searched: {e}", path.display());
            return Looked::Skipped;
        }
    };
    if file.metadata().is_ok_and(|m| m.len() > biggest) {
        return Looked::Skipped;
    }
    let started = Instant::now();
    let mut finder = Finder::new(words);
    let outcome = read(
        file,
        &mut Taker {
            take: &mut |text, piece| {
                let join = match piece {
                    Piece::Line => Join::Line,
                    Piece::SameLine => Join::Same,
                };
                finder.feed(text, join)
            },
            over: &|| stop.load(Ordering::Relaxed) || started.elapsed() > TIME_LIMIT,
        },
    );
    match outcome {
        Outcome::Enough | Outcome::Finished => match finder.finish() {
            Some(snippet) => Looked::Found(snippet),
            None => Looked::NotFound,
        },
        Outcome::NotText => Looked::NotFound,
        Outcome::Unreadable | Outcome::GaveUp => Looked::Skipped,
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // a list of one range is what's meant
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        vec![text.to_owned()]
    }

    #[test]
    fn looks_inside_text_files_on_the_disk() {
        let dir = tempfile::tempdir().expect("temp folder");
        let stop = AtomicBool::new(false);
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "first\r\nthe Due Date is near\r\n").expect("written");
        let Looked::Found(snippet) = look(&file, ReadAs::Text, &words("due date"), &stop) else {
            panic!("not found");
        };
        assert_eq!(snippet.text, "the Due Date is near");
        assert_eq!(snippet.hits, [4..12]);
        let other = look(&file, ReadAs::Text, &words("overdue"), &stop);
        assert_eq!(other, Looked::NotFound);
        // Not the document its name says, and a file that isn't there.
        assert_eq!(
            look(&file, ReadAs::Office, &words("due"), &stop),
            Looked::Skipped
        );
        let gone = dir.path().join("gone.txt");
        assert_eq!(
            look(&gone, ReadAs::Text, &words("due"), &stop),
            Looked::Skipped
        );
    }

    #[test]
    fn a_file_open_for_writing_elsewhere_is_read_and_not_blocked() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().expect("temp folder");
        let file = dir.path().join("log.txt");
        let mut writer = std::fs::File::create(&file).expect("created");
        writer.write_all(b"a needle\n").expect("written");
        let found = look(
            &file,
            ReadAs::Text,
            &words("needle"),
            &AtomicBool::new(false),
        );
        assert!(matches!(found, Looked::Found(_)));
        writer.write_all(b"more").expect("still writable");
    }
}
