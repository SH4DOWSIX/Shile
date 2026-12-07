//! What a finished copy's card says about checking it against the originals (Phase 6 task 7,
//! [`shile_core::file_ops::verify`]): added to the card [`super::ending`] made. The copies that
//! don't match are named, and a button copies those again, which asks before replacing as any copy
//! does. Plain logic, tested here.

use std::path::{Path, PathBuf};

use shile_core::file_ops::verify::Problem;
use shile_core::file_ops::{Checked, Request, paths};
use shile_core::format;

use super::ending::{Ending, Line, MAX_NAMED, Retry};
use crate::file_ops::notices::file_name;
use crate::strings::checking as text;

/// The most characters of a folder's path a line shows.
const PATH_CHARS: usize = 46;

/// Adds how checking went to the card `end`. `all_copied`: the copying itself went well, so the
/// card is only there for this.
pub fn add(end: &mut Ending, checked: &Checked, all_copied: bool) {
    // The wrong ones first, then those nothing is known about.
    let (bad, unsure): (Vec<&Problem>, Vec<&Problem>) = checked
        .problems
        .iter()
        .partition(|p| p.why.worth_copying_again());
    if all_copied {
        end.stopped = checked.problems.is_empty();
        end.title = if !bad.is_empty() {
            text::bad_title(bad.len())
        } else if !unsure.is_empty() {
            text::unsure_title(unsure.len())
        } else {
            text::STOPPED_TITLE.to_owned()
        };
    }
    let mut line = |done, text, detail| end.lines.push(Line { done, text, detail });
    if checked.matching > 0 {
        line(true, text::matching(checked.matching), None);
    }
    for problem in bad.iter().chain(&unsure).take(MAX_NAMED) {
        let folder = problem.copy.parent().unwrap_or(&problem.copy);
        let folder = format::short_path(&folder.display().to_string(), PATH_CHARS);
        line(
            false,
            text::problem(&file_name(&problem.copy), &problem.why),
            Some(text::problem_detail(&problem.why, &folder)),
        );
    }
    if checked.problems.len() > MAX_NAMED {
        line(false, text::more(checked.problems.len() - MAX_NAMED), None);
    }
    if checked.stopped {
        line(
            false,
            text::rest_unchecked(checked.matching > 0 || !checked.problems.is_empty()).to_owned(),
            Some(text::REST_UNCHECKED_DETAIL.to_owned()),
        );
    }
    end.retry = match (end.retry.take(), again(&bad)) {
        (Some(uncopied), Some(wrong)) => Some(both(uncopied, wrong)),
        (uncopied, wrong) => uncopied.or(wrong),
    };
}

/// One button for what wasn't copied and for the wrong copies: using it takes the card away.
fn both(uncopied: Retry, wrong: Retry) -> Retry {
    let each = |request| match request {
        Request::CopyEach { items } => Some(items),
        Request::Copy { sources, dest } => Some(
            sources
                .into_iter()
                .map(|source| (source, dest.clone()))
                .collect(),
        ),
        _ => None,
    };
    match (each(uncopied.request.clone()), each(wrong.request)) {
        (Some(mut items), Some(more)) => {
            items.extend(more);
            Retry {
                label: crate::strings::operations::try_again(items.len()),
                request: Request::CopyEach { items },
                wrong: wrong.wrong,
            }
        }
        // Only copies are checked, so this doesn't come up.
        _ => uncopied,
    }
}

/// Copying the wrong ones again, each into the folder its copy is in. Not one that was given
/// another name ("keep both"): the original's name there belongs to another item.
fn again(bad: &[&Problem]) -> Option<Retry> {
    let same_name = |p: &Problem| match (p.original.file_name(), p.copy.file_name()) {
        (Some(a), Some(b)) => paths::same(Path::new(a), Path::new(b)),
        _ => false,
    };
    let bad: Vec<&&Problem> = bad.iter().filter(|p| same_name(p)).collect();
    let items: Vec<(PathBuf, PathBuf)> = bad
        .iter()
        .filter_map(|p| Some((p.original.clone(), p.copy.parent()?.to_path_buf())))
        .collect();
    (!items.is_empty()).then(|| Retry {
        label: text::copy_again(items.len()),
        request: Request::CopyEach { items },
        wrong: bad.iter().map(|p| p.copy.clone()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use shile_core::FsError;
    use shile_core::file_ops::verify::Mismatch;

    use super::*;

    fn card() -> Ending {
        Ending {
            title: "Copied 2 of 2 items".to_owned(),
            stopped: false,
            lines: Vec::new(),
            retry: None,
        }
    }

    fn problem(original: &str, copy: &str, why: Mismatch) -> Problem {
        Problem {
            original: PathBuf::from(original),
            copy: PathBuf::from(copy),
            why,
        }
    }

    #[test]
    fn wrong_copies_are_named_first_and_can_be_copied_again() {
        let checked = Checked {
            matching: 10,
            problems: vec![
                problem(
                    r"C:\src\gone.txt",
                    r"E:\to\gone.txt",
                    Mismatch::OriginalUnreadable(FsError::NotFound),
                ),
                problem(r"C:\src\p\a.jpg", r"E:\to\p\a.jpg", Mismatch::Differs),
            ],
            stopped: false,
        };
        let mut end = card();
        add(&mut end, &checked, true);
        assert_eq!(end.title, "1 copy doesn't match its original");
        assert!(!end.stopped);
        let lines: Vec<&str> = end.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            lines,
            [
                "10 files match their originals",
                "a.jpg: not the same as the original",
                "gone.txt: not checked, the original can't be read",
            ]
        );
        assert_eq!(end.lines[1].detail.as_deref(), Some(r"in E:\to\p"));
        let retry = end.retry.unwrap();
        assert_eq!(retry.label, "Copy it again");
        assert_eq!(retry.wrong, [PathBuf::from(r"E:\to\p\a.jpg")]);
        assert_eq!(
            retry.request,
            Request::CopyEach {
                items: vec![(PathBuf::from(r"C:\src\p\a.jpg"), PathBuf::from(r"E:\to\p"))]
            }
        );
    }

    /// "a (2).txt" stands beside another "a.txt", which copying again would offer to replace.
    #[test]
    fn a_copy_under_another_name_isnt_offered_again() {
        let renamed = problem(r"C:\src\a.txt", r"E:\to\a (2).txt", Mismatch::Differs);
        assert_eq!(again(&[&renamed]), None);
    }

    #[test]
    fn many_are_counted_and_one_button_covers_uncopied_items_too() {
        let wrong = problem(r"C:\src\a", r"E:\to\a", Mismatch::Missing);
        let checked = Checked {
            matching: 0,
            problems: vec![wrong; 5],
            stopped: false,
        };
        let mut end = card();
        end.retry = Some(Retry {
            label: "Try again".to_owned(),
            wrong: Vec::new(),
            request: Request::Copy {
                sources: vec![PathBuf::from(r"C:\src\held")],
                dest: PathBuf::from(r"E:\to"),
            },
        });
        add(&mut end, &checked, false);
        assert_eq!(end.title, "Copied 2 of 2 items", "the copy's own title");
        assert_eq!(end.lines.len(), MAX_NAMED + 1);
        assert_eq!(end.lines[MAX_NAMED].text, "and 2 more");
        let retry = end.retry.unwrap();
        assert_eq!(retry.label, "Try the 6 again");
        let Request::CopyEach { items } = retry.request else {
            panic!("{:?}", retry.request);
        };
        let held = (PathBuf::from(r"C:\src\held"), PathBuf::from(r"E:\to"));
        assert_eq!((items.len(), &items[0]), (6, &held));
    }

    #[test]
    fn stopping_says_what_wasnt_checked() {
        let checked = Checked {
            matching: 3,
            problems: Vec::new(),
            stopped: true,
        };
        let mut end = card();
        add(&mut end, &checked, true);
        assert!(end.stopped);
        assert_eq!(end.title, "Copied, but not all checked");
        assert_eq!(end.lines[1].text, "The rest wasn't checked");
        assert_eq!(end.retry, None);
    }
}
