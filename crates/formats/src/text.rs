//! Turns the first bytes of a file into text to preview, or says it isn't text.
//!
//! Files come in many encodings. A byte-order mark settles it (UTF-8, UTF-16 little- or
//! big-endian); otherwise valid UTF-8 is read as UTF-8 and anything else as Windows-1252, the
//! old Western default that Notepad also falls back to. A file with NUL bytes or many control
//! characters is a binary file, not text.
//!
//! What comes out is ready to draw: line endings made plain (`\n`), tabs turned into spaces (to
//! the next multiple of [`TAB_WIDTH`]), at most [`MAX_LINES`] lines of at most [`MAX_LINE_CHARS`]
//! characters each, and [`TextSample::cut`] set when that isn't the whole file.

/// How many lines a preview holds.
pub const MAX_LINES: usize = 2_000;
/// How many characters of one line a preview holds (longer lines, as in minified files, are cut).
pub const MAX_LINE_CHARS: usize = 400;
/// Tab stops are this many columns apart.
pub const TAB_WIDTH: usize = 4;
/// How many of the first bytes are checked for signs of a binary file.
const SNIFF_BYTES: usize = 8 * 1024;

/// Text ready to preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSample {
    /// The text, lines separated by `\n` (no `\n` after the last line).
    pub text: String,
    /// Whether this is only the start of the file (more lines or bytes than a preview holds, or
    /// a line cut short).
    pub cut: bool,
}

impl TextSample {
    /// The lines.
    pub fn lines(&self) -> std::str::Split<'_, char> {
        self.text.split('\n')
    }
}

/// Reads `bytes` (the start of a file, or the whole of it when `whole` is true) as text, or
/// `None` if they look like a binary file.
pub fn decode(bytes: &[u8], whole: bool) -> Option<TextSample> {
    let (raw, mut cut) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        utf8(rest, whole)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (utf16(rest, u16::from_le_bytes), !whole)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (utf16(rest, u16::from_be_bytes), !whole)
    } else {
        if looks_binary(bytes) {
            return None;
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), !whole),
            // Valid UTF-8 cut in the middle of a character at the end of what was read.
            Err(e) if !whole && e.error_len().is_none() => (
                String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
                true,
            ),
            Err(_) => (windows_1252(bytes), !whole),
        }
    };
    if !whole {
        // The last line was probably cut short by the read: leave it out (unless it's the only one).
        if let Some(end) = raw.rfind('\n') {
            let (text, _) = tidy(&raw[..end]);
            return Some(TextSample { text, cut: true });
        }
    }
    let (text, tidy_cut) = tidy(&raw);
    cut |= tidy_cut;
    Some(TextSample { text, cut })
}

/// UTF-8 after its byte-order mark: invalid bytes are replaced, a character cut by the read is
/// dropped.
fn utf8(bytes: &[u8], whole: bool) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), !whole),
        Err(e) if !whole && e.error_len().is_none() => (
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
            true,
        ),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), !whole),
    }
}

/// UTF-16 after its byte-order mark; an odd last byte (cut by the read) is dropped.
fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| unit(pair));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// Whether the first bytes look like a binary file: any NUL byte, or more than one in fifty
/// being a control character that text doesn't use.
pub(crate) fn looks_binary(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(SNIFF_BYTES)];
    if start.contains(&0) {
        return true;
    }
    let odd = start
        .iter()
        .filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C | 0x1B))
        .count();
    odd * 50 > start.len()
}

/// Windows-1252: Latin-1 with printable characters in 0x80–0x9F (the five unused codes become
/// the replacement character).
pub(crate) fn windows_1252(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{FFFD}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{FFFD}', 'Ž',
        '\u{FFFD}', '\u{FFFD}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{FFFD}', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

/// Plain line endings, tabs as spaces, and the line limits; says whether anything was cut.
fn tidy(raw: &str) -> (String, bool) {
    let mut out = String::with_capacity(raw.len().min(MAX_LINES * 80));
    let mut cut = false;
    let mut lines = raw.split('\n').peekable();
    let mut count = 0;
    while let Some(line) = lines.next() {
        if count == MAX_LINES {
            cut = true;
            break;
        }
        // A last empty "line" after a final line ending isn't a line.
        if lines.peek().is_none() && line.is_empty() && count > 0 {
            break;
        }
        if count > 0 {
            out.push('\n');
        }
        count += 1;
        cut |= push_line(&mut out, line);
    }
    (out, cut)
}

/// Adds one line (without its ending) with tabs expanded and other control characters dropped;
/// says whether it was cut short.
fn push_line(out: &mut String, line: &str) -> bool {
    let mut column = 0;
    // `\r\n` endings and old Mac `\r` ones: a lone `\r` in the middle is dropped too.
    for c in line.chars() {
        if column >= MAX_LINE_CHARS {
            return true;
        }
        match c {
            '\t' => {
                let next = (column / TAB_WIDTH + 1) * TAB_WIDTH;
                for _ in column..next.min(MAX_LINE_CHARS) {
                    out.push(' ');
                }
                column = next;
            }
            c if c.is_control() => {}
            c => {
                out.push(c);
                column += 1;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(bytes: &[u8]) -> TextSample {
        decode(bytes, true).expect("text")
    }

    #[test]
    fn plain_utf8_is_read_as_is() {
        let s = whole("héllo\nwörld\n".as_bytes());
        assert_eq!(s.text, "héllo\nwörld");
        assert!(!s.cut);
    }

    #[test]
    fn windows_line_endings_and_tabs_are_tidied() {
        let s = whole(b"a\r\n\tb\r\nab\tc");
        assert_eq!(s.text, "a\n    b\nab  c");
    }

    #[test]
    fn byte_order_marks_pick_the_encoding() {
        assert_eq!(whole(b"\xEF\xBB\xBFhi").text, "hi");
        let le: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("hé\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(whole(&le).text, "hé");
        let be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("hé".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(whole(&be).text, "hé");
    }

    #[test]
    fn non_utf8_is_read_as_windows_1252() {
        assert_eq!(whole(b"caf\xE9 \x80 \x93q\x94").text, "café € “q”");
    }

    #[test]
    fn binary_files_are_not_text() {
        assert_eq!(decode(b"MZ\x90\x00\x03\x00", true), None);
        assert_eq!(decode(&[1, 2, 3, 4, 5, 6, 7, 8, b'a'], true), None);
        // Escape sequences (coloured logs) and form feeds are fine.
        assert!(decode(b"\x1b[31mred\x1b[0m\x0c", true).is_some());
    }

    #[test]
    fn a_partial_read_drops_the_cut_line_and_says_so() {
        let s = decode(b"one\ntwo\nthr", false).expect("text");
        assert_eq!(s.text, "one\ntwo");
        assert!(s.cut);
        // A character cut in half by the read isn't garbled.
        let s = decode(
            "ab\nc\u{e9}".as_bytes().split_last().expect("bytes").1,
            false,
        )
        .expect("text");
        assert_eq!(s.text, "ab");
    }

    #[test]
    fn long_files_and_lines_are_cut() {
        let many = "x\n".repeat(MAX_LINES + 5);
        let s = whole(many.as_bytes());
        assert_eq!(s.lines().count(), MAX_LINES);
        assert!(s.cut);
        let wide = "y".repeat(MAX_LINE_CHARS + 1);
        let s = whole(wide.as_bytes());
        assert_eq!(s.text.chars().count(), MAX_LINE_CHARS);
        assert!(s.cut);
    }

    #[test]
    fn empty_files_are_empty_text() {
        let s = whole(b"");
        assert_eq!(s.text, "");
        assert!(!s.cut);
    }
}
