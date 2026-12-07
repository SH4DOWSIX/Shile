//! Which reader looks inside a file, told from its name alone, so files that hold no text (pictures,
//! films, programs, archives) are never opened.

/// How a file's text is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAs {
    /// Plain text or code (the reader still checks that it is).
    Text,
    /// A zip of XML: Word, Excel, PowerPoint and OpenDocument files.
    Office,
    Pdf,
}

/// Word, Excel and PowerPoint since 2007, and OpenDocument.
const OFFICE: &[&str] = &[
    "docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "xltm", "pptx", "pptm", "potx", "ppsx",
    "ppsm", "odt", "ods", "odp",
];

/// Files known to hold no text: never opened. (Anything not listed is opened, and left at once if
/// its first bytes aren't text.)
#[rustfmt::skip]
const NO_TEXT: &[&str] = &[
    // Pictures (SVG is text).
    "jpg", "jpeg", "jfif", "png", "gif", "bmp", "ico", "cur", "webp", "avif", "heic", "heif",
    "tif", "tiff", "psd", "dds", "tga", "cr2", "cr3", "nef", "arw", "dng", "raw", "xcf", "exr",
    // Sound and films ("ts" is left out: it's TypeScript too).
    "mp3", "flac", "wav", "aac", "m4a", "ogg", "opus", "wma", "aif", "aiff", "mid", "mp4", "mkv",
    "avi", "mov", "wmv", "webm", "m4v", "mpg", "mpeg", "flv", "3gp", "m2ts", "vob",
    // Archives and disk images.
    "zip", "7z", "rar", "gz", "tgz", "bz2", "xz", "zst", "lz4", "tar", "cab", "iso", "img", "vhd",
    "vhdx", "vmdk", "vdi", "wim", "esd", "msi", "msp", "msix", "appx", "jar", "apk", "nupkg", "whl",
    "pak", "ucas", "utoc", "rpf", "vpk",
    // Programs and what's built from code.
    "exe", "dll", "sys", "ocx", "scr", "com", "drv", "mui", "node", "pyd", "pyc", "so", "dylib",
    "o", "lib", "a", "rlib", "rmeta", "pdb", "ilk", "class", "wasm", "winmd", "efi",
    // Fonts, databases and other programs' own files.
    "ttf", "otf", "ttc", "woff", "woff2", "eot", "db", "sqlite", "sqlite3", "mdb", "accdb", "pst",
    "ost", "etl", "evtx", "dmp", "lnk", "bin", "cat",
];

/// How the file called `name` is read; `None` when it's known to hold no text.
pub fn read_as(name: &str) -> Option<ReadAs> {
    let ext = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[dot + 1..],
        _ => return Some(ReadAs::Text),
    };
    let is = |list: &[&str]| list.iter().any(|e| e.eq_ignore_ascii_case(ext));
    if ext.eq_ignore_ascii_case("pdf") {
        Some(ReadAs::Pdf)
    } else if is(OFFICE) {
        Some(ReadAs::Office)
    } else if is(NO_TEXT) {
        None
    } else {
        Some(ReadAs::Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_says_how_to_read_it() {
        assert_eq!(read_as("a.PDF"), Some(ReadAs::Pdf));
        assert_eq!(read_as("budget.Xlsx"), Some(ReadAs::Office));
        for text in [
            "notes.txt",
            "main.rs",
            "LICENSE",
            ".gitignore",
            "data.json",
            "pic.svg",
            "a.",
        ] {
            assert_eq!(read_as(text), Some(ReadAs::Text), "{text}");
        }
        for none in ["photo.JPG", "film.mkv", "setup.exe", "old.zip"] {
            assert_eq!(read_as(none), None, "{none}");
        }
    }
}
