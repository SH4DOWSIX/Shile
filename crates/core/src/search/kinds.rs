//! `type:` in search text: kinds of file, each a list of extensions, plus folders.
//!
//! `type:image;video` takes either kind. Each kind answers to a few words (`picture`, `pictures`,
//! `image`, `photo`…), so what comes to mind first works. Extensions are compared ignoring case.

/// A kind of item `type:` can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeGroup {
    Picture,
    Video,
    Audio,
    Document,
    Archive,
    Code,
    Program,
    /// Folders (the only kind that isn't a file).
    Folder,
}

const PICTURE: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "bmp", "webp", "heic", "heif", "avif", "tif", "tiff",
    "svg", "ico", "psd", "raw", "dng", "cr2", "cr3", "nef", "arw", "orf", "rw2",
];
const VIDEO: &[&str] = &[
    "mp4", "m4v", "mkv", "avi", "mov", "wmv", "webm", "mpg", "mpeg", "flv", "3gp", "mts", "m2ts",
    "vob",
];
const AUDIO: &[&str] = &[
    "mp3", "wav", "flac", "aac", "ogg", "oga", "m4a", "wma", "opus", "aiff", "aif", "mid", "midi",
];
const DOCUMENT: &[&str] = &[
    "pdf", "doc", "docx", "docm", "dot", "dotx", "xls", "xlsx", "xlsm", "ppt", "pptx", "pptm",
    "odt", "ods", "odp", "rtf", "txt", "md", "markdown", "csv", "epub", "xps", "pages", "numbers",
    "key",
];
const ARCHIVE: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "iso", "cab",
];
const CODE: &[&str] = &[
    "rs", "c", "h", "cpp", "cc", "hpp", "cs", "java", "kt", "py", "js", "mjs", "ts", "jsx", "tsx",
    "go", "rb", "php", "swift", "lua", "html", "htm", "css", "scss", "json", "xml", "yaml", "yml",
    "toml", "sql", "sh", "ps1", "bat", "cmd", "vue", "dart",
];
const PROGRAM: &[&str] = &[
    "exe",
    "msi",
    "com",
    "appx",
    "msix",
    "appxbundle",
    "msixbundle",
];

impl TypeGroup {
    /// The kind a word names (`pictures`, `Video`…), or `None`.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word.trim().to_ascii_lowercase().as_str() {
            "picture" | "pictures" | "image" | "images" | "photo" | "photos" | "pic" | "pics" => {
                Self::Picture
            }
            "video" | "videos" | "movie" | "movies" => Self::Video,
            "audio" | "music" | "sound" | "sounds" | "song" | "songs" => Self::Audio,
            "document" | "documents" | "doc" | "docs" => Self::Document,
            "archive" | "archives" | "compressed" => Self::Archive,
            "code" | "source" => Self::Code,
            "program" | "programs" | "app" | "apps" | "executable" | "executables" => Self::Program,
            "folder" | "folders" | "dir" | "directory" => Self::Folder,
            _ => return None,
        })
    }

    /// The extensions of this kind (none for folders).
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Picture => PICTURE,
            Self::Video => VIDEO,
            Self::Audio => AUDIO,
            Self::Document => DOCUMENT,
            Self::Archive => ARCHIVE,
            Self::Code => CODE,
            Self::Program => PROGRAM,
            Self::Folder => &[],
        }
    }

    /// Whether an item is of this kind: a folder for [`TypeGroup::Folder`], otherwise a file
    /// whose extension (without the dot) is in the list.
    pub fn takes(self, is_dir: bool, extension: &str) -> bool {
        match self {
            Self::Folder => is_dir,
            _ => {
                !is_dir
                    && self
                        .extensions()
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(extension))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_name_kinds() {
        assert_eq!(TypeGroup::named("Pictures"), Some(TypeGroup::Picture));
        assert_eq!(TypeGroup::named("image"), Some(TypeGroup::Picture));
        assert_eq!(TypeGroup::named("music"), Some(TypeGroup::Audio));
        assert_eq!(TypeGroup::named("docs"), Some(TypeGroup::Document));
        assert_eq!(TypeGroup::named("folders"), Some(TypeGroup::Folder));
        assert_eq!(TypeGroup::named("spreadsheet"), None);
    }

    #[test]
    fn takes_by_extension_and_folder() {
        assert!(TypeGroup::Picture.takes(false, "JPG"));
        assert!(!TypeGroup::Picture.takes(true, "jpg"));
        assert!(TypeGroup::Folder.takes(true, ""));
        assert!(!TypeGroup::Folder.takes(false, ""));
        assert!(TypeGroup::Document.takes(false, "docx"));
        assert!(!TypeGroup::Document.takes(false, ""));
    }

    #[test]
    fn lists_are_lower_case_without_dots_or_repeats() {
        let all = [
            TypeGroup::Picture,
            TypeGroup::Video,
            TypeGroup::Audio,
            TypeGroup::Document,
            TypeGroup::Archive,
            TypeGroup::Code,
            TypeGroup::Program,
        ];
        for group in all {
            let list = group.extensions();
            for (i, e) in list.iter().enumerate() {
                assert_eq!(*e, e.to_ascii_lowercase());
                assert!(!e.contains('.'));
                assert!(!list[..i].contains(e), "{e} twice in {group:?}");
            }
        }
    }
}
