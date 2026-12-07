//! Grouping the folder's list (Phase 4 task 8): the folder's items gathered under headings by
//! type, date modified, date created or size, chosen from the View menu (or Ctrl+K, G, or the
//! palette) and remembered per folder ([`crate::folder_views`]). A heading's click folds its group
//! away or opens it again; folded groups are forgotten when another folder or grouping shows.
//!
//! The rules (which group an item is in, their order, where the headings go) are in
//! [`shile_core::grouping`]. The view applies them last, after the show switches and the filter
//! ([`super::filtering`]): the rows are then in group order, a folded group's items left out,
//! and the list draws a heading line before each group: in the details list
//! ([`super::file_list`]) and in the icons view, where each group starts on a fresh line of cards
//! ([`super::icon_grid`], task 8b).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{App, Context};
use shile_core::Entry;
use shile_core::grouping::{self, Arrangement, GroupBy, Namer};

use super::ExplorerView;
use super::columns;
use crate::folder_views;

/// How the view's list is grouped now.
#[derive(Default)]
pub(super) struct Grouping {
    by: GroupBy,
    /// The headings of the groups folded away.
    collapsed: HashSet<String>,
    arrangement: Arrangement,
}

impl ExplorerView {
    /// Where the headings sit among the rows (no headings when not grouped).
    pub(crate) fn arrangement(&self) -> &Arrangement {
        &self.grouping.arrangement
    }

    /// What the list is grouped by now.
    pub(crate) fn group_by(&self) -> GroupBy {
        self.grouping.by
    }

    /// What the folder shown should be grouped by: its remembered grouping, in the details list
    /// and the icons view (Home, the Bin, the column view and folders being compared never are).
    fn wanted_grouping(&self, cx: &App) -> GroupBy {
        if self.shows_folder()
            && !self.comparing()
            && self.layout(cx) != shile_core::view_layout::Layout::Columns
        {
            folder_views::group_for(&self.folder, cx)
        } else {
            GroupBy::None
        }
    }

    /// Starts afresh for the folder about to show (no group folded); the caller works out the
    /// rows.
    pub(super) fn reset_grouping(&mut self, cx: &App) {
        self.grouping.by = self.wanted_grouping(cx);
        self.grouping.collapsed.clear();
    }

    /// Follows a change of grouping, layout or default made anywhere (the View menu, another tab
    /// on the same folder, the settings): re-groups the rows if what they're grouped by changed.
    pub(super) fn follow_grouping(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted_grouping(cx);
        if wanted == self.grouping.by {
            return;
        }
        self.grouping.by = wanted;
        self.grouping.collapsed.clear();
        self.regroup(cx);
    }

    /// Groups the folder by `by` (remembered for it; the View menu, the keys, the palette).
    pub(crate) fn set_group_by(&mut self, by: GroupBy, cx: &mut Context<Self>) {
        if !self.shows_folder() {
            return;
        }
        let folder = self.folder.clone();
        folder_views::remember_group(&folder, by, cx);
        if by != GroupBy::None {
            self.leave_comparison(cx);
        }
        self.follow_grouping(cx);
    }

    /// The next grouping, going round (Ctrl+K, G).
    pub(super) fn cycle_group_by(&mut self, cx: &mut Context<Self>) {
        let next = folder_views::group_for(&self.folder, cx).next();
        self.set_group_by(next, cx);
    }

    /// Folds the group headed `label` away, or opens it again.
    pub(super) fn toggle_group(&mut self, label: &str, cx: &mut Context<Self>) {
        // While searching, the only heading is "Similar results".
        if self.searching() {
            self.toggle_similar(cx);
            return;
        }
        if !self.grouping.collapsed.remove(label) {
            self.grouping.collapsed.insert(label.to_owned());
        }
        self.regroup(cx);
    }

    /// Folds every group away (`collapse`), or opens them all.
    pub(super) fn set_all_groups(&mut self, collapse: bool, cx: &mut Context<Self>) {
        if !self.grouping.arrangement.is_grouped() || self.searching() {
            return;
        }
        self.grouping.collapsed = if collapse {
            self.grouping
                .arrangement
                .groups()
                .iter()
                .map(|g| g.label.clone())
                .collect()
        } else {
            HashSet::new()
        };
        self.regroup(cx);
    }

    /// Works the rows out again, keeping the selection on the same items (where they still show)
    /// and the cursor's item in view.
    fn regroup(&mut self, cx: &mut Context<Self>) {
        let before = self.recompute_rows();
        self.selection.remap(&before, &self.rows);
        if let Some(row) = self.selection.cursor() {
            self.reveal_row(row, gpui::ScrollStrategy::Nearest, cx);
        }
        cx.notify();
    }

    /// Uses `arrangement` for the rows on screen (search results, [`super::searching`]).
    pub(super) fn use_arrangement(&mut self, arrangement: Arrangement) {
        self.grouping.arrangement = arrangement;
    }

    /// The rows in groups (part of [`Self::recompute_rows`]): `rows` as the filter left them,
    /// returned in group order without the folded groups' items. Ungrouped, they come back as
    /// they were.
    pub(super) fn arrange_rows(&mut self, rows: Arc<[Entry]>) -> Arc<[Entry]> {
        let by = self.grouping.by;
        let order = self.contents.order();
        let reverse = by.reversed_by(order.key, order.descending);
        let local_time = |at: SystemTime| shile_platform::time::local_time(at);
        let namer = Namer {
            type_label: &columns::type_label,
            local_time: &local_time,
            now: local_time(SystemTime::now()),
        };
        let (rows, arrangement) =
            grouping::arrange(rows, by, reverse, &self.grouping.collapsed, &namer);
        self.grouping.arrangement = arrangement;
        rows
    }
}
