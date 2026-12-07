//! Prints the licences of the grammars that colour code in previews, for the text file handed out
//! with Shile (`installer/licences.ps1`).

fn main() {
    println!("{}", two_face::acknowledgement::listing().to_md());
}
