//! Tests for the PDF reader, on small PDFs made here.

use lopdf::{Stream, dictionary};

use super::*;
use crate::content::test_support::collect;

/// A PDF with a page per drawing in `pages`, with the font F1 (letters half as wide as they're
/// high) and the drawing X1 holding `form`.
fn pdf(pages: &[&str], form: &str) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "Test",
        "Encoding" => "WinAnsiEncoding", "FirstChar" => 0,
        "Widths" => vec![Object::Integer(500); 256],
    });
    let form = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form" },
        form.as_bytes().to_vec(),
    ));
    let resources = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font },
        "XObject" => dictionary! { "X1" => form },
    });
    let tree = doc.new_object_id();
    let kids: Vec<Object> = pages
        .iter()
        .map(|page| {
            let content = doc.add_object(Stream::new(dictionary! {}, page.as_bytes().to_vec()));
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => content, "Resources" => resources,
            })
            .into()
        })
        .collect();
    let count = i64::try_from(kids.len()).expect("few pages");
    doc.objects.insert(
        tree,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    doc.compress();
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("saved");
    bytes
}

fn lines(page: &str) -> Vec<String> {
    let (outcome, lines) = collect(|t| read(&pdf(&[page], ""), t));
    assert_eq!(outcome, Outcome::Finished);
    lines
}

#[test]
fn lines_and_pages_come_in_order() {
    let bytes = pdf(
        &[
            "BT /F1 10 Tf 50 700 Td (First line) Tj 0 -12 Td (second) Tj 12 TL T* (third) Tj ET",
            "BT /F1 10 Tf 50 700 Td (Page two) Tj ET",
        ],
        "",
    );
    let (outcome, got) = collect(|t| read(&bytes, t));
    assert_eq!(outcome, Outcome::Finished);
    assert_eq!(got, ["First line", "second", "third", "Page two"]);
}

#[test]
fn scraps_make_words_by_where_they_are() {
    // Small nudges stay inside the word, a big one is a space.
    assert_eq!(
        lines("BT /F1 10 Tf [(Du) 20 (e) -250 (da) -30 (te)] TJ ET"),
        ["Due date"]
    );
    // Each scrap placed by itself: "Due" is 15 wide, so 15 carries on and 18 is a new word.
    assert_eq!(
        lines("BT /F1 10 Tf 1 0 0 1 0 0 Tm (Due) Tj 1 0 0 1 15 0 Tm (ll) Tj ET"),
        ["Duell"]
    );
    assert_eq!(
        lines("BT /F1 10 Tf (Due) Tj ET BT /F1 10 Tf 18 0 Td (date) Tj ET"),
        ["Due date"]
    );
    // The same with the size in the matrix, and drawn sideways.
    assert_eq!(
        lines("BT /F1 1 Tf 0 10 -10 0 5 5 Tm (Due) Tj 0 10 -10 0 5 23 Tm (date) Tj ET"),
        ["Due date"]
    );
}

#[test]
fn drawings_inside_the_page_are_read_but_never_forever() {
    let page = "BT /F1 10 Tf (page) Tj ET q 1 0 0 1 0 -50 cm /X1 Do Q";
    let (_, got) = collect(|t| read(&pdf(&[page], "BT /F1 10 Tf (letterhead) Tj ET"), t));
    assert_eq!(got, ["page", "letterhead"]);
    // A drawing that draws itself.
    let (outcome, _) = collect(|t| read(&pdf(&[page], "/X1 Do /X1 Do"), t));
    assert_eq!(outcome, Outcome::Finished);
}

#[test]
fn reading_stops_once_the_taker_has_enough() {
    let bytes = pdf(
        &["BT /F1 10 Tf (one) Tj ET", "BT /F1 10 Tf (two) Tj ET"],
        "",
    );
    let mut got = Vec::new();
    let outcome = read(
        &bytes,
        &mut Taker {
            take: &mut |text, _| {
                got.push(text.to_owned());
                true
            },
            over: &|| false,
        },
    );
    assert_eq!((outcome, got), (Outcome::Enough, vec!["one".to_owned()]));
}

#[test]
fn damaged_files_are_unreadable_not_a_crash() {
    let read_bytes = |bytes: &[u8]| collect(|t| read(bytes, t)).0;
    assert_eq!(read_bytes(b""), Outcome::Unreadable);
    assert_eq!(read_bytes(b"%PDF-1.5 nothing more"), Outcome::Unreadable);
    let whole = pdf(&["BT /F1 10 Tf (some words) Tj ET"], "");
    for at in (0..whole.len()).step_by(7) {
        let _cut = read_bytes(&whole[..at]);
        let mut scrambled = whole.clone();
        scrambled[at] ^= 0x55;
        let _scrambled = read_bytes(&scrambled);
    }
}
