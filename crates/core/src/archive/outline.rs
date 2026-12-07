//! [`Outline`]: an archive's contents as one indented list, folder by folder, for the preview pane
//! and Quick Look (Phase 6 task 2d).

use std::path::{Path, PathBuf};

use super::Tree;
use crate::entry::Entry;
use crate::sort::natural_cmp;

/// What an archive holds, to show at a glance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// Its first items: each folder followed by what's in it.
    pub lines: Vec<Line>,
    /// How many items there are after those.
    pub more: usize,
    pub folders: usize,
    pub files: usize,
    /// The files' size, unpacked.
    pub bytes: u64,
}

/// One item of an [`Outline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// How many folders it's in.
    pub depth: usize,
    pub entry: Entry,
}

impl Outline {
    /// The outline of `tree`, with at most `limit` lines. Folders come first, then names as in the
    /// list.
    pub fn of(tree: &Tree, limit: usize) -> Self {
        let mut lines = Vec::new();
        // A stack rather than calls into calls: an archive can nest folders as deep as it likes.
        let mut waiting: Vec<(usize, PathBuf, &Entry)> = Vec::new();
        add(tree, Path::new(""), 0, &mut waiting);
        while let Some((depth, path, entry)) = waiting.pop() {
            if lines.len() >= limit {
                break;
            }
            if entry.is_dir() {
                add(tree, &path, depth + 1, &mut waiting);
            }
            lines.push(Line {
                depth,
                entry: entry.clone(),
            });
        }
        let (folders, files) = (tree.folders(), tree.files());
        Self {
            more: (folders + files).saturating_sub(lines.len()),
            lines,
            folders,
            files,
            bytes: tree.bytes(),
        }
    }
}

/// Puts what's in `folder` on the stack, the first item on top.
fn add<'a>(
    tree: &'a Tree,
    folder: &Path,
    depth: usize,
    waiting: &mut Vec<(usize, PathBuf, &'a Entry)>,
) {
    let mut items: Vec<&Entry> = tree.list(folder).unwrap_or_default().iter().collect();
    items.sort_by(|a, b| {
        let files_last = a.is_dir().cmp(&b.is_dir()).reverse();
        files_last.then_with(|| natural_cmp(&a.name, &b.name))
    });
    waiting.extend(
        items
            .into_iter()
            .rev()
            .map(|entry| (depth, folder.join(&entry.name), entry)),
    );
}

#[cfg(test)]
mod tests {
    use super::super::Item;
    use super::*;

    fn tree(files: &[&str]) -> Tree {
        let items: Vec<Item> = files
            .iter()
            .map(|path| Item {
                path: (*path).to_owned(),
                folder: path.ends_with('/'),
                size: 10,
                modified: None,
            })
            .collect();
        Tree::build(&items)
    }

    fn names(outline: &Outline) -> Vec<(usize, &str)> {
        let lines = outline.lines.iter();
        lines.map(|l| (l.depth, l.entry.name.as_str())).collect()
    }

    #[test]
    fn folders_come_first_each_with_what_it_holds() {
        let outline = Outline::of(
            &tree(&[
                "z.txt", "b/10.txt", "b/2.txt", "b/deep/x", "a.txt", "Empty/",
            ]),
            100,
        );
        let expected = [
            (0, "b"),
            (1, "deep"),
            (2, "x"),
            (1, "2.txt"),
            (1, "10.txt"),
            (0, "Empty"),
            (0, "a.txt"),
            (0, "z.txt"),
        ];
        assert_eq!(names(&outline), expected);
        assert_eq!((outline.folders, outline.files), (3, 5));
        assert_eq!((outline.bytes, outline.more), (50, 0));
    }

    #[test]
    fn a_long_one_is_cut_and_says_how_much_is_left() {
        let outline = Outline::of(&tree(&["a/1", "a/2", "b", "c"]), 2);
        assert_eq!(names(&outline), [(0, "a"), (1, "1")]);
        assert_eq!((outline.more, outline.files), (3, 4));
    }

    #[test]
    fn an_empty_one_has_no_lines() {
        assert_eq!(Outline::of(&tree(&[]), 5), Outline::default());
    }
}
