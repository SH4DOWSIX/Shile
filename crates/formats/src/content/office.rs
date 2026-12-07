//! Word, Excel, PowerPoint and OpenDocument files: zips holding XML, read part by part.
//!
//! - **Word**: the document, then headers, footers, notes and comments; a piece per paragraph.
//!   Deleted text kept by "track changes" isn't read.
//! - **Excel**: the texts (kept once for the whole workbook), then each sheet's numbers and the
//!   results of its formulas; a piece per cell.
//! - **PowerPoint**: the slides in order, then their notes; a piece per paragraph.
//! - **OpenDocument**: its one content part; a piece per paragraph (or cell).
//!
//! Elements are told by their name without its prefix (`t` for `w:t`, `x:t` or `t`): programs
//! choose their own prefixes, and the part says what the name means.
//!
//! Files come from anywhere, so what's unpacked is limited ([`MAX_UNPACKED`]) and XML's own ways
//! to pull in other files or repeat text (entities) are never followed. A file protected by a
//! password isn't a zip at all and counts as unreadable.

use std::io::{BufReader, Read, Seek};

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::{Outcome, Piece, Taker};

/// The most unpacked XML read from one file.
const MAX_UNPACKED: u64 = 256 * 1024 * 1024;
/// How many pieces of XML are read between looks at the clock.
const CHECK_EVERY: usize = 2048;

/// What a part holds, so which of its elements are text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// Word's: `w:p` paragraphs of `w:t` texts.
    Word,
    /// Excel's list of texts: `si` of `t`s.
    Texts,
    /// PowerPoint's: `a:p` paragraphs of `a:t` texts.
    Slide,
    /// An Excel sheet: cells with a value `v`, or a text of their own.
    Sheet,
    /// OpenDocument's: everything inside `text:p` and `text:h`.
    Open,
}

/// Which part of a document `name` (inside the zip) is, and where it comes in reading order.
fn part_of(name: &str) -> Option<(u8, Part, u32)> {
    if name == "content.xml" {
        return Some((0, Part::Open, 0));
    }
    let (folder, file) = name.rsplit_once('/')?;
    let stem = file.strip_suffix(".xml")?;
    let number = stem
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0);
    let kind = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    match (folder, kind) {
        ("word", "document") => Some((0, Part::Word, number)),
        ("word", "header" | "footer") => Some((1, Part::Word, number)),
        ("word", "footnotes" | "endnotes" | "comments") => Some((2, Part::Word, number)),
        ("xl", "sharedStrings") => Some((0, Part::Texts, number)),
        ("xl/worksheets", "sheet") => Some((1, Part::Sheet, number)),
        ("ppt/slides", "slide") => Some((0, Part::Slide, number)),
        ("ppt/notesSlides", "notesSlide") => Some((1, Part::Slide, number)),
        _ => None,
    }
}

/// Reads an Office or OpenDocument file.
pub fn read<F: Read + Seek>(file: F, taker: &mut Taker<'_>) -> Outcome {
    let Ok(mut zip) = ZipArchive::new(BufReader::new(file)) else {
        return Outcome::Unreadable;
    };
    let mut parts: Vec<(u8, Part, u32, String)> = zip
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?.into_owned();
            let (place, part, number) = part_of(&name)?;
            Some((place, part, number, name))
        })
        .collect();
    if parts.is_empty() {
        return Outcome::Unreadable;
    }
    parts.sort();
    let mut left = MAX_UNPACKED;
    for (_, part, _, name) in parts {
        let Ok(entry) = zip.by_name(&name) else {
            return Outcome::Unreadable;
        };
        let mut xml = Reader::from_reader(BufReader::new(entry.take(left)));
        let outcome = read_part(&mut xml, part, taker);
        let used = xml.buffer_position();
        // Cut off by the limit, the XML looks damaged: say what really happened.
        if used >= left {
            return Outcome::GaveUp;
        }
        left -= used;
        if outcome != Outcome::Finished {
            return outcome;
        }
    }
    Outcome::Finished
}

/// Reads one part's text.
fn read_part(
    xml: &mut Reader<impl std::io::BufRead>,
    part: Part,
    taker: &mut Taker<'_>,
) -> Outcome {
    // What's in the document matters more than whether every tag is closed properly.
    xml.config_mut().check_end_names = false;
    let mut buffer = Vec::new();
    let mut line = String::new();
    // Inside an element whose text counts (how many deep).
    let mut reading = 0usize;
    // A sheet's cell holding a number into the list of texts, not a value of its own.
    let mut refers = false;
    let mut events = 0usize;
    loop {
        events += 1;
        if events.is_multiple_of(CHECK_EVERY) && (taker.over)() {
            return Outcome::GaveUp;
        }
        buffer.clear();
        match xml.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) => {
                let name = tag.local_name();
                if part == Part::Sheet && name.as_ref() == b"c" {
                    refers = tag
                        .try_get_attribute("t")
                        .ok()
                        .flatten()
                        .is_some_and(|t| t.value.as_ref() == b"s");
                }
                if is_text(part, name.as_ref(), refers) {
                    reading += 1;
                }
                // A break or tab with something inside it, or a nested paragraph.
                if is_gap(part, name.as_ref()) {
                    line.push(' ');
                }
            }
            Ok(Event::Empty(tag)) if is_gap(part, tag.local_name().as_ref()) => line.push(' '),
            Ok(Event::End(tag)) => {
                let name = tag.local_name();
                if is_text(part, name.as_ref(), refers) {
                    reading = reading.saturating_sub(1);
                }
                if ends_piece(part, name.as_ref()) && !line.is_empty() {
                    if (taker.take)(&line, Piece::Line) {
                        return Outcome::Enough;
                    }
                    line.clear();
                }
            }
            Ok(Event::Text(text)) if reading > 0 => match text.decode() {
                Ok(text) => line.push_str(&text),
                Err(_) => return Outcome::Unreadable,
            },
            Ok(Event::CData(text)) if reading > 0 => match text.decode() {
                Ok(text) => line.push_str(&text),
                Err(_) => return Outcome::Unreadable,
            },
            // `&amp;`, `&#8217;`: the built-in ones only.
            Ok(Event::GeneralRef(reference)) if reading > 0 => {
                if let Ok(Some(c)) = reference.resolve_char_ref() {
                    line.push(c);
                } else if let Ok(name) = reference.decode()
                    && let Some(text) = quick_xml::escape::resolve_predefined_entity(&name)
                {
                    line.push_str(text);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(_) => return Outcome::Unreadable,
        }
    }
    if !line.is_empty() && (taker.take)(&line, Piece::Line) {
        return Outcome::Enough;
    }
    Outcome::Finished
}

/// Whether the text inside the element `name` counts.
fn is_text(part: Part, name: &[u8], refers: bool) -> bool {
    match part {
        Part::Word | Part::Texts | Part::Slide => name == b"t",
        Part::Sheet => name == b"t" || (name == b"v" && !refers),
        Part::Open => matches!(name, b"p" | b"h"),
    }
}

/// Whether the element `name` is a space: a tab, a line break.
fn is_gap(part: Part, name: &[u8]) -> bool {
    match part {
        Part::Word => matches!(name, b"tab" | b"br" | b"cr"),
        Part::Slide => name == b"br",
        Part::Open => matches!(name, b"s" | b"tab" | b"line-break"),
        Part::Texts | Part::Sheet => false,
    }
}

/// Whether a paragraph or cell ends with the element `name`.
fn ends_piece(part: Part, name: &[u8]) -> bool {
    match part {
        Part::Word | Part::Slide => name == b"p",
        Part::Texts => name == b"si",
        Part::Sheet => name == b"c",
        Part::Open => matches!(name, b"p" | b"h"),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::content::test_support::collect;

    fn document(parts: &[(&str, &str)]) -> Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in parts {
            zip.start_file(*name, SimpleFileOptions::default())
                .expect("started");
            zip.write_all(xml.as_bytes()).expect("written");
        }
        zip.finish().expect("finished")
    }

    fn lines(parts: &[(&str, &str)]) -> Vec<String> {
        let (outcome, lines) = collect(|t| read(document(parts), t));
        assert_eq!(outcome, Outcome::Finished);
        lines
    }

    #[test]
    fn word_paragraphs_come_out_whole() {
        let got = lines(&[
            (
                "word/header1.xml",
                "<w:hdr><w:p><w:r><w:t>Top</w:t></w:r></w:p></w:hdr>",
            ),
            (
                "word/document.xml",
                r#"<?xml version="1.0"?><w:document><w:body>
                <w:p><w:r><w:t xml:space="preserve">Due </w:t></w:r><w:r><w:t>da</w:t></w:r>
                <w:r><w:t>te &amp; caf&#233;</w:t><w:tab/><w:t>x</w:t></w:r></w:p>
                <w:p><w:del><w:r><w:delText>gone</w:delText></w:r></w:del>
                <w:r><w:instrText>PAGE</w:instrText><w:t>second</w:t></w:r></w:p>
                </w:body></w:document>"#,
            ),
            ("word/styles.xml", "<w:t>not text</w:t>"),
        ]);
        assert_eq!(got, ["Due date & café x", "second", "Top"]);
    }

    #[test]
    fn excel_gives_texts_numbers_and_results() {
        let got = lines(&[
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1"><v>4021.5</v></c>
                <c r="C1" t="str"><f>A1</f><v>result</v></c>
                <c r="D1" t="inlineStr"><is><t>inline</t></is></c></row></sheetData></worksheet>"#,
            ),
            (
                "xl/sharedStrings.xml",
                "<sst><si><t>Budget</t></si><si><r><t>two </t></r><r><t>parts</t></r></si></sst>",
            ),
        ]);
        assert_eq!(got, ["Budget", "two parts", "4021.5", "result", "inline"]);
    }

    /// Programs built on Microsoft's Open XML SDK write `x:` before Excel's names; any prefix is
    /// allowed everywhere.
    #[test]
    fn other_prefixes_are_read_too() {
        let got = lines(&[
            (
                "xl/worksheets/sheet1.xml",
                r#"<x:worksheet><x:row><x:c t="s"><x:v>0</x:v></x:c><x:c><x:v>7</x:v></x:c></x:row></x:worksheet>"#,
            ),
            (
                "xl/sharedStrings.xml",
                "<x:sst><x:si><x:t>Budget</x:t></x:si><x:si><x:t>Total</x:t></x:si></x:sst>",
            ),
        ]);
        assert_eq!(got, ["Budget", "Total", "7"]);
        let got = lines(&[(
            "word/document.xml",
            "<document><p><t>one</t><br/><t>two</t></p><p><t>three</t></p></document>",
        )]);
        assert_eq!(got, ["one two", "three"]);
    }

    #[test]
    fn slides_come_in_order_then_notes() {
        let slide = |text: &str| format!("<p:sld><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>");
        let (one, two, ten, note) = (slide("one"), slide("two"), slide("ten"), slide("note"));
        let got = lines(&[
            ("ppt/notesSlides/notesSlide1.xml", &note),
            ("ppt/slides/slide10.xml", &ten),
            ("ppt/slides/slide2.xml", &two),
            ("ppt/slides/slide1.xml", &one),
        ]);
        assert_eq!(got, ["one", "two", "ten", "note"]);
    }

    #[test]
    fn open_document_text_is_read_through_its_formatting() {
        let got = lines(&[(
            "content.xml",
            "<office:text><text:h>Title</text:h><text:p>a<text:s/><text:span>b</text:span>c</text:p>\
             </office:text>",
        )]);
        assert_eq!(got, ["Title", "a bc"]);
    }

    #[test]
    fn damaged_and_other_files_are_unreadable_not_a_crash() {
        let read_bytes = |bytes: &[u8]| collect(|t| read(Cursor::new(bytes), t)).0;
        assert_eq!(read_bytes(b"not a zip"), Outcome::Unreadable);
        assert_eq!(read_bytes(b""), Outcome::Unreadable);
        // A zip that isn't a document.
        let other = document(&[("readme.txt", "hello")]).into_inner();
        assert_eq!(read_bytes(&other), Outcome::Unreadable);
        // Cut short or scrambled anywhere: some outcome, never a panic.
        let text = "<w:p><w:t>some words here</w:t></w:p>".repeat(50);
        let whole = document(&[("word/document.xml", &text)]).into_inner();
        for at in 0..whole.len() {
            let _cut = read_bytes(&whole[..at]);
            let mut scrambled = whole.clone();
            scrambled[at] ^= 0x55;
            let _scrambled = read_bytes(&scrambled);
        }
    }

    /// Entities a document declares itself (the "billion laughs" trick, other files) aren't used.
    #[test]
    fn declared_entities_are_never_followed() {
        let got = lines(&[(
            "word/document.xml",
            r#"<!DOCTYPE d [<!ENTITY a "aaaa"><!ENTITY f SYSTEM "file:///C:/secret.txt">]>
            <w:p><w:t>x&a;&f;y</w:t></w:p>"#,
        )]);
        assert_eq!(got, ["xy"]);
    }
}
