//! Searching inside files from the search box (Phase 5 task 6; DESIGN.md "Search"): what
//! [`super::searching`] does differently when `content:` words are typed.
//!
//! The files whose names and filters fit are read for the words, a few at a time
//! ([`shile_core::search::inside`]; one file is read by [`crate::inside_files`]). Which files:
//! those the whole-PC index lists, newest first, when it covers the folder; else those a walk
//! finds. Each result is an ordinary row, higher than usual, with the line found under its name
//! and the words marked in it.
//!
//! What each file gave is remembered while the words stay the same ([`Seen`]), so the search runs
//! again quickly after Shile changes something or another filter is typed.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::archives::BrowseFs;
use gpui::{
    AnyElement, App, HighlightStyle, IntoElement as _, ParentElement as _, Rems, Styled as _,
    StyledText, div,
};
use gpui_component::v_flex;
use shile_core::Entry;
use shile_core::search::Reach;
use shile_core::search::index::answer::{self, AnswerJob, ToRead};
use shile_core::search::inside::run::ReadJob;
use shile_core::search::inside::{self, Files, Seen, Snippet};
use shile_core::search::walk::{Job, Snapshot};
use shile_core::view_layout::Layout;
use shile_ui::{Colors, fonts, metrics};

use super::ExplorerView;
use super::searching::Source;
use crate::strings::search as text;
use crate::{inside_files, settings};

/// How many files are read at once (opening a file is mostly waiting).
const READ_AT_ONCE: usize = 8;

/// Runs a search inside files on the calling (helper) thread: reads the files the `source` gives
/// for the `content:` words of `walk`'s query.
pub(super) fn run(
    walk: &Job<'_>,
    from_index: &AnswerJob<'_>,
    source: Source,
    seen: &Seen,
    stop: &AtomicBool,
    send: &mut dyn FnMut(Snapshot),
) {
    let words = walk.query.content();
    let look = |path: &std::path::Path, kind, stop: &AtomicBool| {
        inside_files::look(path, kind, words, stop)
    };
    let job = ReadJob {
        look: &look,
        seen,
        threads: READ_AT_ONCE,
        // Not background mode: the user is waiting for these.
        prepare_thread: &shile_platform::background::ease_this_thread,
        order: walk.order,
    };
    let listed = |to_read: ToRead| Files::Listed {
        root: &walk.root,
        files: to_read.files,
        newest_only: to_read.newest_only,
    };
    let files = match source {
        Source::WholePc(lists) => match answer::whole_to_read(from_index, &lists, stop) {
            Some(to_read) => listed(to_read),
            // Stopped.
            None => return,
        },
        Source::Folder(list) => list
            .and_then(|list| answer::below_to_read(from_index, &list, &walk.root, stop))
            .map_or(Files::Walk(walk, &BrowseFs), listed),
    };
    inside::run(&job, files, stop, send);
}

impl ExplorerView {
    /// Whether the results shown are files read for `content:` words.
    fn searching_inside(&self) -> bool {
        self.searching()
            && self
                .search
                .query
                .as_ref()
                .is_some_and(|q| !q.content().is_empty())
    }

    /// How high the details list's rows are: the row density's, or higher while each has the line
    /// found under its name.
    pub(crate) fn list_row_height(&self, cx: &App) -> Rems {
        let usual = metrics::row_height(settings::current(cx).row_density);
        if self.searching_inside() && self.layout(cx) == Layout::Details {
            metrics::SNIPPET_ROW_HEIGHT
        } else {
            usual
        }
    }

    /// The line found inside the file `entry`.
    pub(super) fn snippet(&self, entry: &Entry) -> Option<Arc<Snippet>> {
        if !self.searching_inside() {
            return None;
        }
        self.search
            .seen
            .snippet(&entry.path_in(&self.folder.path()))
    }

    /// Whether a search inside files that's running again has found as much as is still on
    /// screen from before, so its results can take over before it's done.
    pub(super) fn catches_up(&self, snapshot: &Snapshot) -> bool {
        snapshot.inside.is_some()
            && self
                .search
                .shown
                .as_ref()
                .is_none_or(|shown| snapshot.as_typed.len() >= shown.as_typed.len())
    }

    /// The status bar's text while searching inside files, once there's something to say.
    pub(super) fn inside_status(&self) -> Option<String> {
        let shown = self.search.shown.as_ref()?;
        let place = match self.search.reach {
            Reach::WholePc => text::INSIDE_WHOLE_PC.to_owned(),
            _ => text::inside_folder(&self.folder.name()),
        };
        Some(text::status_inside(
            shown.as_typed.len(),
            &place,
            shown.inside.as_ref()?,
            (shown.done && !self.search.quiet).then_some(shown.elapsed.as_secs_f64()),
            shown.capped,
        ))
    }
}

/// A row's icon and name (`cell`) with the line found inside the file under them.
pub(super) fn with_snippet(
    cell: AnyElement,
    found: &Snippet,
    color: gpui::Hsla,
    c: &Colors,
) -> AnyElement {
    let mark = HighlightStyle {
        color: Some(c.accent),
        background_color: Some(c.accent.opacity(0.14)),
        ..HighlightStyle::default()
    };
    let marks: Vec<_> = found.hits.iter().map(|hit| (hit.clone(), mark)).collect();
    v_flex()
        .min_w_0()
        .child(cell)
        .child(
            div()
                .pl(metrics::SNIPPET_INDENT)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_family(fonts::MONO_FAMILY)
                .text_size(metrics::SNIPPET_TEXT)
                .text_color(color)
                .child(StyledText::new(found.text.clone()).with_highlights(marks)),
        )
        .into_any_element()
}
