//! A folder view's part in comparing two folders (Phase 6 task 6; [`crate::compare`] watches both
//! views and hands each what the other holds).
//!
//! While comparing, the view is a plain details list: not grouped, no folders opened in place, in the
//! order both sides share (a heading's click changes it for both; the folder's own isn't touched).
//! Its rows are worked out from both folders' lists ([`shile_core::compare::lines`]), so each line
//! stands opposite its match. Where this side has none there's a "Not here" gap: a line without a row,
//! so nothing can select, open or change it. Until both folders are listed, the list is as ever: a
//! folder still being read must not make the other side's items look missing.
//!
//! Choosing the icons or column view, or a grouping, ends the comparison, and so does searching
//! subfolders or the whole PC.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, div,
};
use gpui_component::h_flex;
use shile_core::compare::across::{self, Going};
use shile_core::compare::lines::{self, Insides, Lines, Rules, Tally};
use shile_core::compare::{Side, Verdict};
use shile_core::file_ops::paths;
use shile_core::filter::NameFilter;
use shile_core::grouping::Arrangement;
use shile_core::loader::Status;
use shile_core::sort::SortOrder;
use shile_core::{Entry, EntryKind, Visibility};
use shile_ui::components::text_tooltip;
use shile_ui::metrics::{self, dp};
use shile_ui::{ActiveColors as _, Colors};

use super::ExplorerView;
use crate::strings::compare as text;

/// What both views work their rows out from (left, then right).
#[derive(Clone)]
pub(crate) struct Shared {
    /// The folders compared now.
    pub folders: [PathBuf; 2],
    /// Everything in them, once listed.
    pub lists: [Option<Arc<[Entry]>>; 2],
    pub order: SortOrder,
    /// Leave out what's the same on both sides.
    pub hide_same: bool,
    /// What's typed in the filter boxes.
    pub filters: [Option<String>; 2],
    /// What's known of the folders both have.
    pub insides: Arc<Insides>,
}

impl Shared {
    /// Two folders nothing is known about yet.
    pub(crate) fn new(folders: [PathBuf; 2], order: SortOrder) -> Self {
        Self {
            folders,
            lists: [None, None],
            order,
            hide_same: false,
            filters: [None, None],
            insides: Arc::default(),
        }
    }

    /// Whether the rows would be the same.
    fn same_as(&self, other: &Self) -> bool {
        let same_list = |i: usize| match (&self.lists[i], &other.lists[i]) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.folders == other.folders
            && same_list(0)
            && same_list(1)
            && self.order == other.order
            && self.hide_same == other.hide_same
            && self.filters == other.filters
            && Arc::ptr_eq(&self.insides, &other.insides)
    }
}

/// A view's state while it's one side of a comparison.
pub(super) struct Comparing {
    side: Side,
    shared: Shared,
    /// The other list's scroll position: keys that move this list move it too.
    other_scroll: UniformListScrollHandle,
    /// What the lines come to (`None` while they aren't lined up).
    tally: Option<Tally>,
    /// How each row compares.
    verdicts: Vec<Verdict>,
    /// Something was chosen that can't be shown while comparing.
    over: bool,
    /// How often F5 was pressed.
    refreshes: u32,
}

impl Comparing {
    fn index(&self) -> usize {
        usize::from(self.side == Side::Right)
    }

    /// The lines both sides show, once both folders are listed.
    fn line_up(&self, visibility: &Visibility) -> Option<Lines> {
        let shared = &self.shared;
        let [Some(left), Some(right)] = &shared.lists else {
            return None;
        };
        let filters = shared
            .filters
            .each_ref()
            .map(|typed| typed.as_deref().and_then(NameFilter::new));
        let rules = Rules {
            order: shared.order,
            hide_same: shared.hide_same,
            visibility,
            filters: filters.each_ref().map(Option::as_ref),
        };
        Some(lines::line_up(left, right, &shared.insides, &rules))
    }
}

/// How far a view's folder is listed.
pub(crate) enum Listed {
    Reading,
    Read(Arc<[Entry]>),
    /// Not, or only partly: what's missing from it may well be there.
    Unreadable,
}

/// What a comparison needs to know about one of its views.
pub(crate) struct SideFacts {
    pub folder: PathBuf,
    pub listed: Listed,
    pub order: SortOrder,
    pub filter: Option<String>,
    pub visibility: Visibility,
    pub refreshes: u32,
}

impl ExplorerView {
    /// Whether the view is one side of a comparison.
    pub(super) fn comparing(&self) -> bool {
        self.comparing.is_some()
    }

    /// The folder shown, if it can be compared: a real one, not being searched.
    pub(crate) fn comparable_folder(&self) -> Option<PathBuf> {
        let folder = self.place().folder()?;
        let real = !folder.is_server() && !self.in_archive() && !self.searching();
        real.then(|| folder.path())
    }

    /// What the comparison needs to know; `None` when this view can't go on with it.
    pub(crate) fn side_facts(&self) -> Option<SideFacts> {
        let comparing = self.comparing.as_ref().filter(|c| !c.over)?;
        Some(SideFacts {
            folder: self.comparable_folder()?,
            listed: match self.contents.status() {
                Status::Ready => Listed::Read(self.contents.entries().clone()),
                Status::Loading => Listed::Reading,
                Status::Failed(_) | Status::Partial(_) => Listed::Unreadable,
            },
            order: comparing.shared.order,
            filter: self.filter_query().map(str::to_owned),
            visibility: self.visibility,
            refreshes: comparing.refreshes,
        })
    }

    /// Becomes one side of a comparison.
    pub(crate) fn start_comparing(
        &mut self,
        side: Side,
        shared: Shared,
        other_scroll: UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) {
        self.comparing = Some(Comparing {
            side,
            shared,
            other_scroll,
            tally: None,
            verdicts: Vec::new(),
            over: false,
            refreshes: 0,
        });
        self.comparing_changed(cx);
    }

    /// The comparison is over: the folder shows as it did before.
    pub(crate) fn stop_comparing(&mut self, cx: &mut Context<Self>) {
        if self.comparing.take().is_some() {
            self.comparing_changed(cx);
            if let Some(row) = self.selection.cursor() {
                self.reveal_row(row, gpui::ScrollStrategy::Nearest, cx);
            }
        }
    }

    /// Takes in what both sides hold now.
    pub(crate) fn follow_comparison(&mut self, shared: &Shared, cx: &mut Context<Self>) {
        let Some(comparing) = &mut self.comparing else {
            return;
        };
        if comparing.shared.same_as(shared) {
            return;
        }
        comparing.shared = shared.clone();
        self.compare_again(cx);
    }

    fn comparing_changed(&mut self, cx: &mut Context<Self>) {
        // Neither groups nor folders opened in place while comparing.
        self.follow_grouping(cx);
        self.inline_follow_setting(cx);
        self.compare_again(cx);
    }

    fn compare_again(&mut self, cx: &mut Context<Self>) {
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        cx.notify();
    }

    /// The rows while comparing (part of [`Self::recompute_rows`]), once both folders are listed.
    pub(super) fn compared_rows(&mut self) -> Option<(Arc<[Entry]>, Arrangement)> {
        let comparing = self.comparing.as_mut()?;
        comparing.tally = None;
        comparing.verdicts.clear();
        let mine = comparing.index();
        // On the way to another folder: what's known is about the last one.
        if !paths::same(&self.folder.path(), &comparing.shared.folders[mine]) {
            return None;
        }
        // This view knows its own list and filter first; the other side hears of them in a moment.
        match self.contents.status() {
            Status::Ready => comparing.shared.lists[mine] = Some(self.contents.entries().clone()),
            Status::Loading => {}
            Status::Failed(_) | Status::Partial(_) => comparing.shared.lists[mine] = None,
        }
        comparing.shared.filters[mine] = self.filter.as_ref().map(|f| f.query().to_owned());
        let lines = comparing.line_up(&self.visibility)?;
        let side = lines::side(&lines, comparing.side);
        comparing.tally = Some(lines.tally);
        comparing.verdicts = side.verdicts;
        Some((side.rows, side.arrangement))
    }

    /// What the lines come to, while they're lined up.
    pub(crate) fn compared_tally(&self) -> Option<Tally> {
        self.comparing.as_ref()?.tally
    }

    /// Whether copying from this side to the other takes what's selected (else all that's missing or
    /// older there).
    pub(crate) fn sends_selected(&self) -> bool {
        self.selection.count() > 0
    }

    /// Whether it's known what copying from this side takes: every folder concerned looked into.
    pub(crate) fn can_send_across(&self) -> bool {
        let Some((comparing, tally)) = self.comparing.as_ref().and_then(|c| Some((c, c.tally?)))
        else {
            return false;
        };
        let pending = |row: usize| comparing.verdicts.get(row) == Some(&Verdict::Pending);
        tally.pending == 0 || (self.sends_selected() && !self.selection.rows().any(pending))
    }

    /// What copying from this side to the other takes now ([`Self::can_send_across`]).
    pub(crate) fn to_send_across(&self) -> Option<Vec<Going>> {
        let comparing = self.comparing.as_ref().filter(|c| c.tally.is_some())?;
        let pairs = comparing.line_up(&self.visibility)?.pairs;
        let (side, shared) = (comparing.side, &comparing.shared);
        if !self.sends_selected() {
            return across::missing_and_newer(&pairs, side, &shared.folders, &shared.insides);
        }
        let names: HashSet<_> = self
            .selection
            .rows()
            .filter_map(|row| Some(self.rows.get(row)?.real_name().into_owned()))
            .collect();
        across::chosen(&pairs, &names, side, &shared.folders, &shared.insides)
    }

    /// What was selected has been copied to the other side: it's selected no more.
    pub(crate) fn sent_across(&mut self, cx: &mut Context<Self>) {
        if self.comparing() {
            self.selection.clear();
            cx.notify();
        }
    }

    /// The order both lists are in, while comparing.
    pub(super) fn compared_order(&self) -> Option<SortOrder> {
        self.comparing.as_ref().map(|c| c.shared.order)
    }

    /// Sorts both lists (the comparison takes the order to the other side). Returns `false` if this
    /// view isn't comparing.
    pub(super) fn sort_compared(&mut self, order: SortOrder, cx: &mut Context<Self>) -> bool {
        let Some(comparing) = &mut self.comparing else {
            return false;
        };
        comparing.shared.order = order;
        self.compare_again(cx);
        true
    }

    /// Something was chosen that a comparison can't show: it ends.
    pub(super) fn leave_comparison(&mut self, cx: &mut Context<Self>) {
        if let Some(comparing) = &mut self.comparing {
            comparing.over = true;
            cx.notify();
        }
    }

    /// F5: the folders both sides have are looked into again too.
    pub(super) fn compare_afresh(&mut self) {
        if let Some(comparing) = &mut self.comparing {
            comparing.refreshes += 1;
        }
    }

    /// The other list, if a key moving this one should move it too.
    pub(super) fn list_opposite(&self) -> Option<&UniformListScrollHandle> {
        let comparing = self.comparing.as_ref()?;
        comparing.tally.map(|_| &comparing.other_scroll)
    }

    /// What the list says when the comparison leaves it without a single line.
    pub(super) fn compared_message(&self) -> Option<&'static str> {
        let tally = self.compared_tally()?;
        let filtered = self
            .comparing
            .as_ref()
            .is_some_and(|c| c.shared.filters.iter().any(Option::is_some));
        (self.arrangement().line_count() == 0 && !filtered).then_some(if tally.same > 0 {
            text::ALL_SAME_HIDDEN
        } else {
            text::BOTH_EMPTY
        })
    }

    /// Row `row`'s label, if it differs from what's opposite.
    pub(super) fn compared_label(&self, row: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let comparing = self.comparing.as_ref()?;
        let verdict = *comparing.verdicts.get(row)?;
        let folder = self.rows.get(row)?.kind == EntryKind::Dir;
        let label = label(verdict, comparing.side, folder)?;
        Some(label.render(row, cx.colors()))
    }
}

/// The room the strip takes under the toolbar (the window draws it, over both sides).
pub(super) fn strip_room(view: &ExplorerView) -> Option<impl IntoElement + use<>> {
    view.comparing()
        .then(|| div().flex_none().h(metrics::COMPARE_STRIP_HEIGHT))
}

/// The Name column's icon and name, with the label at its end.
pub(super) fn with_label(name: AnyElement, label: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .child(div().flex().flex_1().min_w_0().child(name))
        .child(label)
        .into_any_element()
}

/// Opposite an item only the other side has. Nothing to click: it's the list's empty space.
pub(super) fn gap(height: gpui::Rems, c: &Colors) -> AnyElement {
    div()
        .w_full()
        .h(height)
        .px(dp(12.))
        .py(dp(3.))
        .child(
            h_flex()
                .size_full()
                .justify_center()
                .border_1()
                .border_dashed()
                .border_color(c.chip)
                .rounded(dp(5.))
                .text_size(metrics::TEXT_SMALL)
                .text_color(c.faint)
                .child(text::NOT_HERE),
        )
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    /// Only on this side.
    Only,
    /// The later one, or worth a look.
    Newer,
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Label {
    text: &'static str,
    tone: Tone,
    tip: Option<&'static str>,
}

/// The label of an item on `side` (`folder`: it's a folder), or none if it's the same on both.
fn label(verdict: Verdict, side: Side, folder: bool) -> Option<Label> {
    let (text, tone, tip) = match verdict {
        Verdict::Same => return None,
        Verdict::OnlyIn(_) => (text::ONLY_HERE, Tone::Only, None),
        Verdict::Newer(newer) if newer == side => (text::NEWER, Tone::Newer, None),
        Verdict::Newer(_) => (text::OLDER, Tone::Quiet, None),
        Verdict::Differs => {
            let tip = if folder {
                text::DIFFERENT_FOLDER_TIP
            } else {
                text::DIFFERENT_FILE_TIP
            };
            (text::DIFFERENT, Tone::Newer, Some(tip))
        }
        Verdict::OtherKind => (text::DIFFERENT, Tone::Newer, Some(text::DIFFERENT_KIND_TIP)),
        Verdict::Unsure => (text::UNSURE, Tone::Quiet, Some(text::UNSURE_TIP)),
        Verdict::Pending => (text::CHECKING, Tone::Quiet, None),
    };
    Some(Label { text, tone, tip })
}

impl Label {
    fn render(self, row: usize, c: &Colors) -> AnyElement {
        let wash = metrics::COMPARE_LABEL_WASH;
        let (color, back) = match self.tone {
            Tone::Only => (c.only_here, c.only_here.opacity(wash)),
            Tone::Newer => (c.newer, c.newer.opacity(wash)),
            Tone::Quiet => (c.muted, c.panel),
        };
        let chip = h_flex()
            .id(("compare-label", row))
            .flex_none()
            .h(metrics::COMPARE_LABEL_HEIGHT)
            .px(dp(7.))
            .ml(dp(8.))
            .rounded(dp(4.))
            .bg(back)
            .text_size(metrics::COMPARE_LABEL_TEXT)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .whitespace_nowrap()
            .child(self.text);
        match self.tip {
            Some(tip) => chip.tooltip(text_tooltip(tip)).into_any_element(),
            None => chip.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_say_how_this_side_compares() {
        let said = |verdict, side| label(verdict, side, false).map(|l| l.text);
        assert_eq!(said(Verdict::Same, Side::Left), None);
        let newer = Verdict::Newer(Side::Left);
        assert_eq!(said(newer, Side::Left), Some(text::NEWER));
        assert_eq!(said(newer, Side::Right), Some(text::OLDER));
        // Never unmarked while it isn't known to be the same.
        assert!(said(Verdict::Pending, Side::Left).is_some());
        assert!(said(Verdict::Unsure, Side::Left).is_some());
    }
}
