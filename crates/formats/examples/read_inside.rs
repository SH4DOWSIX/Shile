//! Prints the text Shile finds inside a file when searching with `content:`, with how long reading
//! took: `cargo run -p shile-formats --example read_inside -- <file>`.

use std::time::Instant;

use shile_formats::content::{Outcome, Piece, Taker, office, pdf, text};

fn main() -> std::io::Result<()> {
    for path in std::env::args_os().skip(1) {
        let path = std::path::PathBuf::from(path);
        let started = Instant::now();
        let (mut out, mut lines) = (String::new(), 0usize);
        let mut taker = Taker {
            take: &mut |piece, how| {
                if how == Piece::Line {
                    out.push('\n');
                    lines += 1;
                }
                out.push_str(piece);
                false
            },
            over: &|| false,
        };
        let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
        let outcome: Outcome = match ext.to_str() {
            Some("pdf") => pdf::read(&std::fs::read(&path)?, &mut taker),
            Some("docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp") => {
                office::read(std::fs::File::open(&path)?, &mut taker)
            }
            _ => text::read(&mut std::fs::File::open(&path)?, &mut taker),
        };
        let took = started.elapsed();
        println!("{out}");
        eprintln!(
            "{}: {outcome:?}, {lines} lines in {took:.1?}",
            path.display()
        );
    }
    Ok(())
}
