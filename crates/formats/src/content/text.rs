//! Plain text and code, read in chunks and handed over line by line.
//!
//! The encodings are the previews' ([`crate::text`]): a byte-order mark settles it (UTF-8,
//! UTF-16); otherwise each line is UTF-8, or Windows-1252 where it isn't valid UTF-8. A file whose
//! first bytes aren't text is left there.

use std::io::Read;

use super::{Outcome, Piece, Taker};
use crate::text::{looks_binary, windows_1252};

/// How much is read at a time.
const CHUNK: usize = 64 * 1024;
/// A line longer than this many bytes (minified code, data on one line) comes in pieces.
const LONGEST_PIECE: usize = 64 * 1024;

/// How the bytes become text.
#[derive(Clone, Copy)]
enum Encoding {
    /// UTF-8, or Windows-1252 line by line.
    Bytes,
    Utf16(fn([u8; 2]) -> u16),
}

/// Reads `file` as text.
pub fn read(file: &mut dyn Read, taker: &mut Taker<'_>) -> Outcome {
    let mut pending: Vec<u8> = Vec::with_capacity(CHUNK * 2);
    let mut chunk = vec![0u8; CHUNK];
    let mut encoding = None;
    // The piece before was cut from the same line.
    let mut mid_line = false;
    loop {
        if (taker.over)() {
            return Outcome::GaveUp;
        }
        let got = match file.read(&mut chunk) {
            Ok(got) => got,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Outcome::Unreadable,
        };
        pending.extend_from_slice(&chunk[..got]);
        // A byte-order mark is three bytes at most.
        if encoding.is_none() && pending.len() < 3 && got > 0 {
            continue;
        }
        let how = match encoding {
            Some(how) => how,
            None => {
                let (how, mark) = match pending.as_slice() {
                    [0xEF, 0xBB, 0xBF, ..] => (Encoding::Bytes, 3),
                    [0xFF, 0xFE, ..] => (Encoding::Utf16(u16::from_le_bytes), 2),
                    [0xFE, 0xFF, ..] => (Encoding::Utf16(u16::from_be_bytes), 2),
                    other if looks_binary(other) => return Outcome::NotText,
                    _ => (Encoding::Bytes, 0),
                };
                pending.drain(..mark);
                encoding = Some(how);
                how
            }
        };
        let used = hand_over(&pending, how, got == 0, &mut mid_line, taker);
        let Some(used) = used else {
            return Outcome::Enough;
        };
        pending.drain(..used);
        if got == 0 {
            return Outcome::Finished;
        }
    }
}

/// Hands over the whole lines in `bytes` (all of it at the `end` of the file, and the start of a
/// line that has grown too long). Gives how many bytes were used, `None` when the taker has had
/// enough.
fn hand_over(
    bytes: &[u8],
    encoding: Encoding,
    end: bool,
    mid_line: &mut bool,
    taker: &mut Taker<'_>,
) -> Option<usize> {
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        let (len, ending) = match line_end(rest, encoding) {
            Some(found) => found,
            None if end => (rest.len(), 0),
            None if rest.len() >= LONGEST_PIECE => (whole_characters(rest, encoding), 0),
            None => break,
        };
        let line = &rest[..len];
        let piece = if *mid_line {
            Piece::SameLine
        } else {
            Piece::Line
        };
        let enough = match encoding {
            Encoding::Bytes => match std::str::from_utf8(line) {
                Ok(text) => (taker.take)(text, piece),
                Err(_) => (taker.take)(&windows_1252(line), piece),
            },
            Encoding::Utf16(unit) => {
                let units = line.as_chunks::<2>().0.iter().map(|&pair| unit(pair));
                let text: String = char::decode_utf16(units)
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                (taker.take)(&text, piece)
            }
        };
        if enough {
            return None;
        }
        *mid_line = ending == 0;
        at += len + ending;
    }
    Some(at)
}

/// Where the first line of `bytes` ends: its length and that of the line break after it.
fn line_end(bytes: &[u8], encoding: Encoding) -> Option<(usize, usize)> {
    match encoding {
        Encoding::Bytes => memchr::memchr(b'\n', bytes).map(|at| (at, 1)),
        Encoding::Utf16(unit) => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .position(|&pair| unit(pair) == u16::from(b'\n'))
            .map(|at| (at * 2, 2)),
    }
}

/// How much of `bytes` (the start of a long line) can be handed over without cutting a character.
fn whole_characters(bytes: &[u8], encoding: Encoding) -> usize {
    match encoding {
        Encoding::Bytes => match std::str::from_utf8(bytes) {
            // Only a character cut short by the end of what was read.
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => bytes.len(),
        },
        Encoding::Utf16(unit) => {
            let whole = bytes.len() / 2 * 2;
            // Not between the two halves of a pair.
            match bytes[..whole].last_chunk::<2>() {
                Some(&last) if (0xD800..0xDC00).contains(&unit(last)) => whole - 2,
                _ => whole,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::test_support::collect;

    /// A file that gives only a few bytes at a time.
    struct Slow<'a>(&'a [u8], usize);

    impl Read for Slow<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = self.1.min(self.0.len()).min(out.len());
            out[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    fn lines(bytes: &[u8]) -> Vec<String> {
        let (outcome, whole) = collect(|t| read(&mut &*bytes, t));
        assert_eq!(outcome, Outcome::Finished);
        // However the file arrives, the same text comes out.
        for step in [1, 3, 7] {
            let (_, slow) = collect(|t| read(&mut Slow(bytes, step), t));
            assert_eq!(slow, whole, "{step} bytes at a time");
        }
        whole
    }

    fn utf16(text: &str, mark: [u8; 2], bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        mark.into_iter()
            .chain(text.encode_utf16().flat_map(bytes))
            .collect()
    }

    #[test]
    fn lines_come_out_in_every_encoding() {
        assert_eq!(lines("héllo\nwörld".as_bytes()), ["héllo", "wörld"]);
        assert_eq!(lines(b"\xEF\xBB\xBFhi\nyou\n"), ["hi", "you"]);
        assert_eq!(lines(b"caf\xE9\nplain"), ["café", "plain"]);
        let text = "hé\n\u{1F600}x\u{0A0A}";
        for file in [
            utf16(text, [0xFF, 0xFE], u16::to_le_bytes),
            utf16(text, [0xFE, 0xFF], u16::to_be_bytes),
        ] {
            assert_eq!(lines(&file), ["hé", "\u{1F600}x\u{0A0A}"]);
        }
        assert!(lines(b"").is_empty());
        assert_eq!(lines(b"a"), ["a"]);
    }

    #[test]
    fn long_lines_come_whole_in_pieces() {
        let long = "é".repeat(LONGEST_PIECE * 2);
        let file = format!("x{long}\nnext");
        let (_, got) = collect(|t| read(&mut file.as_bytes(), t));
        assert_eq!(got.len(), 2);
        assert!(got[0] == format!("x{long}"));
        let wide = "\u{1F600}".repeat(LONGEST_PIECE);
        let file = utf16(&format!("x{wide}"), [0xFF, 0xFE], u16::to_le_bytes);
        let (_, got) = collect(|t| read(&mut file.as_slice(), t));
        assert!(got == [format!("x{wide}")]);
    }

    #[test]
    fn binary_files_are_left_at_once() {
        let (outcome, got) = collect(|t| read(&mut &b"MZ\x90\x00\x03\x00"[..], t));
        assert_eq!((outcome, got.len()), (Outcome::NotText, 0));
    }

    #[test]
    fn reading_stops_when_the_taker_has_enough_or_gives_up() {
        let mut count = 0;
        let outcome = read(
            &mut &b"a\nb\nc\n"[..],
            &mut Taker {
                take: &mut |_, _| {
                    count += 1;
                    count == 2
                },
                over: &|| false,
            },
        );
        assert_eq!((outcome, count), (Outcome::Enough, 2));
        let outcome = read(
            &mut &b"a\n"[..],
            &mut Taker {
                take: &mut |_, _| false,
                over: &|| true,
            },
        );
        assert_eq!(outcome, Outcome::GaveUp);
    }
}
