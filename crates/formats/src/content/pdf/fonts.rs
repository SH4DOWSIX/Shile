//! A PDF's fonts: what the codes in its strings mean, and how wide each letter is.

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Encoding, Object};

/// The width (in thousandths of the text's size) of letters whose font doesn't say.
const USUAL_WIDTH: f32 = 500.;
/// A font's tables are read up to this many codes.
const MAX_CODES: u32 = 0x1_0000;

/// A font, ready to read strings with.
pub(super) struct Font<'a> {
    /// `None`: an encoding that can't be read, so its strings give no text.
    encoding: Option<Encoding<'a>>,
    /// Codes are two bytes each (composite fonts).
    pub two_bytes: bool,
    /// Letters' widths, in thousandths of the text's size.
    widths: HashMap<u32, f32>,
    other_width: f32,
}

impl<'a> Font<'a> {
    /// Reads the font `font`, unpacking at most `limit` bytes at a time.
    pub fn new(font: &'a Dictionary, document: &'a Document, limit: usize) -> Self {
        let two_bytes = font.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0");
        let encoding = font.get_font_encoding_with_limit(document, limit).ok();
        let (widths, other_width) = if two_bytes {
            composite_widths(font, document)
        } else {
            simple_widths(font, document)
        };
        Self {
            encoding,
            two_bytes,
            widths,
            other_width,
        }
    }

    /// The codes in a string.
    pub fn codes<'b>(&self, bytes: &'b [u8]) -> impl Iterator<Item = u32> + use<'b> {
        bytes
            .chunks(if self.two_bytes { 2 } else { 1 })
            .map(|code| code.iter().fold(0, |sum, &b| sum * 256 + u32::from(b)))
    }

    /// A letter's width, as a part of the text's size.
    pub fn width(&self, code: u32) -> f32 {
        self.widths.get(&code).copied().unwrap_or(self.other_width) / 1000.
    }

    /// What a string says: joined letters ("ﬁ") taken apart, invisible ones left out.
    pub fn text(&self, bytes: &[u8]) -> String {
        let Some(raw) = self
            .encoding
            .as_ref()
            .and_then(|e| Document::decode_text(e, bytes).ok())
        else {
            return String::new();
        };
        let mut text = String::with_capacity(raw.len());
        for c in raw.chars() {
            match c {
                '\u{FB00}' => text.push_str("ff"),
                '\u{FB01}' => text.push_str("fi"),
                '\u{FB02}' => text.push_str("fl"),
                '\u{FB03}' => text.push_str("ffi"),
                '\u{FB04}' => text.push_str("ffl"),
                '\u{FB05}' | '\u{FB06}' => text.push_str("st"),
                // Soft hyphens, zero-width characters, letters with no meaning given.
                '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{FEFF}' | '\u{FFFD}' => {}
                c if c.is_control() => {}
                c => text.push(c),
            }
        }
        text
    }
}

/// A one-byte font's widths: a list starting at `FirstChar`.
fn simple_widths(font: &Dictionary, document: &Document) -> (HashMap<u32, f32>, f32) {
    let first = font
        .get_deref(b"FirstChar", document)
        .and_then(Object::as_i64)
        .ok()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    let listed = font
        .get_deref(b"Widths", document)
        .and_then(Object::as_array);
    // A Type 3 font measures in its own units: its matrix gives their size.
    let unit = font
        .get_deref(b"FontMatrix", document)
        .and_then(Object::as_array)
        .ok()
        .and_then(|m| m.first()?.as_float().ok())
        .map_or(1., |x| x.abs() * 1000.);
    let widths = listed
        .into_iter()
        .flatten()
        .zip(first..MAX_CODES)
        .filter_map(|(width, code)| Some((code, deref(width, document).as_float().ok()? * unit)))
        .collect();
    (widths, USUAL_WIDTH)
}

/// A composite font's widths: runs of `first [w w w]` and `first last w`.
fn composite_widths(font: &Dictionary, document: &Document) -> (HashMap<u32, f32>, f32) {
    let mut widths = HashMap::new();
    let descendant = font
        .get_deref(b"DescendantFonts", document)
        .and_then(Object::as_array)
        .ok()
        .and_then(|fonts| deref(fonts.first()?, document).as_dict().ok());
    let Some(descendant) = descendant else {
        return (widths, 1000.);
    };
    let other = descendant
        .get_deref(b"DW", document)
        .and_then(Object::as_float)
        .unwrap_or(1000.);
    let listed = descendant
        .get_deref(b"W", document)
        .and_then(Object::as_array);
    let mut runs = listed.into_iter().flatten().map(|o| deref(o, document));
    let code = |o: &Object| o.as_i64().ok().and_then(|n| u32::try_from(n).ok());
    while let (Some(first), Some(next)) = (runs.next(), runs.next()) {
        let Some(first) = code(first) else { break };
        if let Ok(each) = next.as_array() {
            for (width, code) in each.iter().zip(first..MAX_CODES) {
                if let Ok(width) = deref(width, document).as_float() {
                    widths.insert(code, width);
                }
            }
        } else {
            let (Some(last), Some(Ok(width))) = (code(next), runs.next().map(Object::as_float))
            else {
                break;
            };
            widths.extend((first..=last.min(MAX_CODES)).map(|code| (code, width)));
        }
    }
    (widths, other)
}

/// The object itself, when `object` only points to it.
fn deref<'a>(object: &'a Object, document: &'a Document) -> &'a Object {
    document
        .dereference(object)
        .map_or(object, |(_, object)| object)
}
