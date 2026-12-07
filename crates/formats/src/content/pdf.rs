//! PDF files, page by page.
//!
//! A PDF holds no lines or words, only letters drawn at places on a page, often in scraps of a few
//! letters. `lopdf` takes the file apart; the text is put together here: each scrap's place and
//! width (from the fonts' own tables) say whether it carries on the word before it, starts a new
//! word or starts a new line.
//!
//! Scanned pages have no text, and a PDF needing a password can't be read. Run only in a helper
//! process ([`super`]): the library is careful with damaged files, but a hostile one could still
//! take a lot of time or memory.

mod fonts;
mod layout;

use std::collections::HashMap;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, LoadOptions, Object, Stream};

use super::{Outcome, Piece, Taker};
use fonts::Font;
use layout::{Layout, Matrix};

/// The most unpacked data read for one part of the file (a page's drawing, a font's table).
const MAX_UNPACKED: usize = 64 * 1024 * 1024;
/// Drawings inside drawings are followed this many deep.
const MAX_DEPTH: usize = 6;
/// How many drawing steps are read between looks at the clock.
const CHECK_EVERY: usize = 4096;

/// Reads the PDF in `bytes`.
pub fn read(bytes: &[u8], taker: &mut Taker<'_>) -> Outcome {
    let options = LoadOptions::with_max_decompressed_size(MAX_UNPACKED);
    let Ok(document) = Document::load_mem_with_options(bytes, options) else {
        return Outcome::Unreadable;
    };
    if document.is_encrypted() {
        return Outcome::Unreadable;
    }
    let mut reader = PageReader {
        document: &document,
        fonts: HashMap::new(),
        layout: Layout::default(),
        steps: 0,
    };
    let mut pages = 0usize;
    for page in document.page_iter() {
        pages += 1;
        if (taker.over)() {
            return Outcome::GaveUp;
        }
        if let Some(outcome) = reader.page(page, taker) {
            return outcome;
        }
    }
    if pages == 0 {
        return Outcome::Unreadable;
    }
    Outcome::Finished
}

/// What drawing is done with: saved and put back by `q` and `Q`.
#[derive(Clone)]
struct State<'a> {
    /// From the drawing's own measures to the page's.
    place: Matrix,
    font: Option<std::rc::Rc<Font<'a>>>,
    size: f32,
    letter_gap: f32,
    word_gap: f32,
    stretch: f32,
    leading: f32,
}

impl Default for State<'_> {
    fn default() -> Self {
        Self {
            place: Matrix::ONE,
            font: None,
            size: 1.,
            letter_gap: 0.,
            word_gap: 0.,
            stretch: 1.,
            leading: 0.,
        }
    }
}

struct PageReader<'a> {
    document: &'a Document,
    /// Fonts met so far, by where they are in memory (the document doesn't move).
    fonts: HashMap<*const Dictionary, std::rc::Rc<Font<'a>>>,
    layout: Layout,
    steps: usize,
}

/// The number operand `n` is.
fn number(operation: &Operation, n: usize) -> f32 {
    operation
        .operands
        .get(n)
        .and_then(|o| o.as_float().ok())
        .filter(|x| x.is_finite())
        .unwrap_or(0.)
}

fn matrix(operation: &Operation) -> Matrix {
    Matrix(std::array::from_fn(|n| number(operation, n)))
}

impl<'a> PageReader<'a> {
    /// Reads one page. `Some` ends the reading.
    fn page(&mut self, page: lopdf::ObjectId, taker: &mut Taker<'_>) -> Option<Outcome> {
        // A page that can't be read is passed over: the others may hold the words.
        let content = self
            .document
            .get_page_content_with_limit(page, MAX_UNPACKED)
            .ok()?;
        let (own, shared) = self.document.get_page_resources(page).ok()?;
        let mut resources: Vec<&'a Dictionary> = own.into_iter().collect();
        resources.extend(
            shared
                .into_iter()
                .filter_map(|id| self.document.get_dictionary(id).ok()),
        );
        let drawn = self.draw(&content, &resources, State::default(), 0, taker);
        drawn.or_else(|| self.hand_over(true, taker))
    }

    /// Gives the taker the lines finished so far (the last one too at the page's `end`).
    fn hand_over(&mut self, end: bool, taker: &mut Taker<'_>) -> Option<Outcome> {
        for line in self.layout.take_lines(end) {
            if (taker.take)(&line, Piece::Line) {
                return Some(Outcome::Enough);
            }
        }
        None
    }

    /// Follows the drawing steps in `content`. `Some` ends the reading.
    fn draw(
        &mut self,
        content: &[u8],
        resources: &[&'a Dictionary],
        mut state: State<'a>,
        depth: usize,
        taker: &mut Taker<'_>,
    ) -> Option<Outcome> {
        let mut saved: Vec<State<'a>> = Vec::new();
        // Where the text and its line start, inside a text block.
        let (mut text, mut line) = (Matrix::ONE, Matrix::ONE);
        let Ok(content) = Content::decode(content) else {
            return None;
        };
        for step in &content.operations {
            self.steps += 1;
            if self.steps.is_multiple_of(CHECK_EVERY) {
                if (taker.over)() {
                    return Some(Outcome::GaveUp);
                }
                if let Some(outcome) = self.hand_over(false, taker) {
                    return Some(outcome);
                }
            }
            match step.operator.as_str() {
                "q" if saved.len() < 256 => saved.push(state.clone()),
                "Q" => {
                    if let Some(before) = saved.pop() {
                        state = before;
                    }
                }
                "cm" => state.place = matrix(step).then(state.place),
                "BT" => (text, line) = (Matrix::ONE, Matrix::ONE),
                "Tf" => {
                    let name = step.operands.first().and_then(|o| o.as_name().ok());
                    state.font = name.and_then(|name| self.font(name, resources));
                    state.size = number(step, 1);
                }
                "Tc" => state.letter_gap = number(step, 0),
                "Tw" => state.word_gap = number(step, 0),
                "Tz" => state.stretch = number(step, 0) / 100.,
                "TL" => state.leading = number(step, 0),
                "Tm" => {
                    line = matrix(step);
                    text = line;
                }
                "Td" | "TD" => {
                    if step.operator == "TD" {
                        state.leading = -number(step, 1);
                    }
                    line = Matrix::moved(number(step, 0), number(step, 1)).then(line);
                    text = line;
                }
                "T*" | "'" | "\"" => {
                    line = Matrix::moved(0., -state.leading).then(line);
                    text = line;
                    if step.operator == "\"" {
                        state.word_gap = number(step, 0);
                        state.letter_gap = number(step, 1);
                    }
                    if let Some(shown) = step.operands.last() {
                        self.show(shown, &state, &mut text);
                    }
                }
                "Tj" => {
                    if let Some(shown) = step.operands.first() {
                        self.show(shown, &state, &mut text);
                    }
                }
                "TJ" => {
                    let scraps = step.operands.first().and_then(|o| o.as_array().ok());
                    for scrap in scraps.into_iter().flatten() {
                        match scrap.as_float() {
                            // A nudge between letters, in thousandths of the text's size.
                            Ok(nudge) => {
                                let by = -nudge / 1000. * state.size * state.stretch;
                                text = Matrix::moved(by, 0.).then(text);
                            }
                            Err(_) => self.show(scrap, &state, &mut text),
                        }
                    }
                }
                "Do" if depth < MAX_DEPTH => {
                    let name = step.operands.first().and_then(|o| o.as_name().ok());
                    if let Some(form) = name.and_then(|name| self.form(name, resources))
                        && let Some(outcome) = self.draw_form(form, resources, &state, depth, taker)
                    {
                        return Some(outcome);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Draws a drawing kept apart from the page (a letterhead, a page placed on another).
    fn draw_form(
        &mut self,
        form: &'a Stream,
        outer: &[&'a Dictionary],
        state: &State<'a>,
        depth: usize,
        taker: &mut Taker<'_>,
    ) -> Option<Outcome> {
        let content = form.get_plain_content_with_limit(MAX_UNPACKED).ok()?;
        let mut state = state.clone();
        if let Ok(Ok(own)) = form
            .dict
            .get_deref(b"Matrix", self.document)
            .map(Object::as_array)
            && own.len() == 6
        {
            let own = Matrix(std::array::from_fn(|n| own[n].as_float().unwrap_or(0.)));
            state.place = own.then(state.place);
        }
        let resources = match form
            .dict
            .get_deref(b"Resources", self.document)
            .and_then(Object::as_dict)
        {
            Ok(own) => vec![own],
            Err(_) => outer.to_vec(),
        };
        self.draw(&content, &resources, state, depth + 1, taker)
    }

    /// The drawing called `name`, if it is one (and not a picture).
    fn form(&self, name: &[u8], resources: &[&'a Dictionary]) -> Option<&'a Stream> {
        let object = self.resource(b"XObject", name, resources)?;
        let stream = object.as_stream().ok()?;
        let kind = stream.dict.get(b"Subtype").and_then(Object::as_name).ok()?;
        (kind == b"Form").then_some(stream)
    }

    /// The thing of a `kind` called `name` in the page's resources.
    fn resource(
        &self,
        kind: &[u8],
        name: &[u8],
        resources: &[&'a Dictionary],
    ) -> Option<&'a Object> {
        resources.iter().find_map(|r| {
            r.get_deref(kind, self.document)
                .and_then(Object::as_dict)
                .and_then(|of_kind| of_kind.get_deref(name, self.document))
                .ok()
        })
    }

    fn font(&mut self, name: &[u8], resources: &[&'a Dictionary]) -> Option<std::rc::Rc<Font<'a>>> {
        let font = self.resource(b"Font", name, resources)?.as_dict().ok()?;
        let document = self.document;
        let known = self.fonts.entry(std::ptr::from_ref(font));
        Some(
            known
                .or_insert_with(|| std::rc::Rc::new(Font::new(font, document, MAX_UNPACKED)))
                .clone(),
        )
    }

    /// Places the string `shown` at `at` (text space) and moves past it.
    fn show(&mut self, shown: &Object, state: &State<'a>, at: &mut Matrix) {
        let (Ok(bytes), Some(font)) = (shown.as_str(), &state.font) else {
            return;
        };
        let mut wide = 0.;
        for code in font.codes(bytes) {
            wide += font.width(code) * state.size + state.letter_gap;
            // Word spacing applies to the one-byte space only.
            if code == 32 && !font.two_bytes {
                wide += state.word_gap;
            }
        }
        let wide = wide * state.stretch;
        let start = at.then(state.place);
        let past = Matrix::moved(wide, 0.).then(*at);
        self.layout.add(
            &font.text(bytes),
            start,
            past.then(state.place),
            state.size.abs(),
        );
        *at = past;
    }
}

#[cfg(test)]
#[path = "pdf/tests.rs"]
mod tests;
