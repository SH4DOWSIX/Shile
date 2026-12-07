//! The PDF helper for real: Shile's own exe started as `--pdf-host` and asked about PDFs, good and
//! bad; and a program that isn't a helper at all.

#![allow(clippy::expect_used)] // tests

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use shile_core::search::inside::Looked;
use shile_platform::pdf_helper::PdfHelpers;

/// A one-page PDF saying `text` (with no table of where things are: readers find them anyway).
fn write_pdf(path: &Path, text: &str) {
    let drawing = format!("BT /F1 12 Tf 50 700 Td ({text}) Tj ET");
    let pdf = format!(
        "%PDF-1.4\n\
         1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
         2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
         3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n\
         4 0 obj\n<< /Length {} >>\nstream\n{drawing}\nendstream\nendobj\n\
         5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n\
         trailer\n<< /Root 1 0 R /Size 6 >>\n%%EOF\n",
        drawing.len()
    );
    std::fs::write(path, pdf).expect("written");
}

fn words(text: &str) -> Vec<String> {
    vec![text.to_owned()]
}

#[test]
fn the_helper_looks_inside_pdfs_and_survives_bad_ones() {
    let dir = tempfile::tempdir().expect("temp folder");
    let good = dir.path().join("bill é.pdf");
    let bad = dir.path().join("bad.pdf");
    write_pdf(&good, "The invoice is due on Friday");
    std::fs::write(&bad, b"%PDF-1.4 and then nonsense").expect("written");
    let helpers = PdfHelpers::starting(PathBuf::from(env!("CARGO_BIN_EXE_shile")));
    let stop = AtomicBool::new(false);
    for _ in 0..2 {
        match helpers.look(&good, &words("INVOICE is"), &stop) {
            Looked::Found(snippet) => assert_eq!(snippet.text, "The invoice is due on Friday"),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            helpers.look(&good, &words("receipt"), &stop),
            Looked::NotFound
        );
        assert_eq!(
            helpers.look(&bad, &words("invoice"), &stop),
            Looked::Skipped
        );
    }
    let gone = dir.path().join("gone.pdf");
    assert_eq!(helpers.look(&gone, &words("x"), &stop), Looked::Skipped);
}

#[test]
fn a_helper_that_ends_at_once_only_skips_the_file() {
    let dir = tempfile::tempdir().expect("temp folder");
    let file = dir.path().join("a.pdf");
    write_pdf(&file, "words");
    // A program that isn't a helper: it complains about its argument and ends.
    let helpers = PdfHelpers::starting(PathBuf::from(r"C:\Windows\System32\where.exe"));
    let looked = helpers.look(&file, &words("words"), &AtomicBool::new(false));
    assert_eq!(looked, Looked::Skipped);
}
