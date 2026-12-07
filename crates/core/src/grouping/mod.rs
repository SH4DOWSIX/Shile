//! Grouping the list (Phase 4 task 8): the items gathered under headings by type, date
//! modified, date created or size, each group in the list's sort order, and any group folded
//! away (collapsed) to its heading.
//!
//! [`arrange`] turns the rows on screen into grouped rows (a collapsed group's items left out, so
//! the keyboard, selection and Ctrl+A only reach what can be seen) and an [`Arrangement`]: where
//! the headings sit among them. The list then draws *lines*: each heading takes one line, each
//! item one line, and [`Arrangement::line`] / [`Arrangement::line_of_item`] go between the two.
//!
//! Groups come in a natural order: types A to Z, newest dates first, smallest sizes first; when
//! the list is sorted by the same thing the other way round, the groups turn round too
//! (`reverse`). Folders always come first when grouping by type or size, as their own group.
//! Pure: the caller says how to name a type and how to turn a moment into local time.

mod buckets;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

pub use buckets::{DateGroup, SizeGroup};

use crate::box_select::Hit;
use crate::entry::Entry;
use crate::format::LocalTime;
use crate::sort::SortKey;

/// What the list is grouped by. Stored by name (`"none"`, `"type"`, ...).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    /// Not grouped.
    #[default]
    None,
    /// By the Type column's text ("Text Document", "File folder").
    Type,
    /// By when items were last modified.
    Modified,
    /// By when items were created.
    Created,
    /// By size (folders apart).
    Size,
}

impl GroupBy {
    /// Every choice, in the View menu's order.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Type,
        Self::Modified,
        Self::Created,
        Self::Size,
    ];

    /// The name the View menu shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Type => "Type",
            Self::Modified => "Date modified",
            Self::Created => "Date created",
            Self::Size => "Size",
        }
    }

    /// The next choice, going round (a key goes through them).
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|&g| g == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// Whether the groups should turn round from their natural order for a list sorted by
    /// `key` (`descending`): only when it's sorted by the same thing the other way round.
    pub fn reversed_by(self, key: SortKey, descending: bool) -> bool {
        match self {
            Self::None => false,
            Self::Type => key == SortKey::Type && descending,
            // Dates naturally run newest first.
            Self::Modified => key == SortKey::Modified && !descending,
            Self::Created => key == SortKey::Created && !descending,
            Self::Size => key == SortKey::Size && descending,
        }
    }
}

/// How the caller names a type and reads local time, so this module needs no Windows calls.
pub struct Namer<'a> {
    /// The Type column's text for an item.
    pub type_label: &'a dyn Fn(&Entry) -> String,
    /// A moment in local time (`None` if Windows can't say).
    pub local_time: &'a dyn Fn(SystemTime) -> Option<LocalTime>,
    /// Now, in local time.
    pub now: Option<LocalTime>,
}

/// Where a group stands among the others: folders first, then the group's place in its
/// natural order (dates and sizes), then its name (types, case ignored).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct GroupKey {
    /// False for the folders' group (always first, never turned round).
    after_folders: bool,
    date: Option<DateGroup>,
    size: Option<SizeGroup>,
    name: String,
}

impl GroupKey {
    fn of(entry: &Entry, by: GroupBy, namer: &Namer<'_>) -> (Self, String) {
        let mut key = Self {
            after_folders: true,
            date: None,
            size: None,
            name: String::new(),
        };
        let label = match by {
            GroupBy::None => String::new(),
            GroupBy::Type => {
                let label = (namer.type_label)(entry);
                key.after_folders = !entry.opens_as_folder();
                key.name = label.to_lowercase();
                label
            }
            GroupBy::Modified | GroupBy::Created => {
                let when = if by == GroupBy::Modified {
                    entry.modified
                } else {
                    entry.created
                };
                let local = when.and_then(namer.local_time);
                let group = match namer.now {
                    Some(now) => DateGroup::of(local, now),
                    None => DateGroup::Unknown,
                };
                key.date = Some(group);
                group.label()
            }
            GroupBy::Size if entry.opens_as_folder() => {
                key.after_folders = false;
                FOLDERS.to_owned()
            }
            GroupBy::Size => {
                let group = SizeGroup::of(entry.size);
                key.size = Some(group);
                group.label().to_owned()
            }
        };
        (key, label)
    }
}

/// The heading of the folders' group when grouping by size.
pub const FOLDERS: &str = "Folders";

/// One group as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Its heading ("Today", "Text Document").
    pub label: String,
    /// How many items it holds (shown or not), not counting what shows inside folders opened in
    /// the list.
    pub total: usize,
    /// Whether it's folded away to its heading.
    pub collapsed: bool,
    /// The line its heading is on.
    pub heading_line: usize,
    /// The row of its first item (where it would be, when collapsed).
    pub first_row: usize,
    /// How many of its items are rows (0 when collapsed).
    pub shown: usize,
}

/// What one line of a grouped list holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// A group's heading (its index in [`Arrangement::groups`]).
    Heading(usize),
    /// An item (its row).
    Item(usize),
    /// Room left opposite an item only the other folder has (comparing two folders,
    /// [`Arrangement::with_gaps`]). Not an item: it has no row.
    Gap,
    /// Past the end (empty space).
    Past,
}

/// Where the headings (or gaps, never both) sit among the rows. With neither, each line is the
/// row of the same number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    groups: Vec<Group>,
    /// The lines left empty, first to last.
    gaps: Vec<usize>,
    rows: usize,
}

impl Arrangement {
    /// No grouping, over `rows` rows.
    pub fn ungrouped(rows: usize) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }

    /// `rows` rows, ungrouped, with the lines `gaps` (first to last) left empty between them.
    pub fn with_gaps(rows: usize, gaps: Vec<usize>) -> Self {
        Self {
            gaps,
            rows,
            ..Self::default()
        }
    }

    /// `before` rows without a heading, then one group under the heading `label` holding
    /// `total` items, `shown` of them as rows (0 when `collapsed`). Search results use it: the
    /// items matching as typed, then "Similar results".
    pub fn with_tail_group(
        before: usize,
        label: String,
        total: usize,
        collapsed: bool,
        shown: usize,
    ) -> Self {
        let shown = if collapsed { 0 } else { shown };
        Self {
            groups: vec![Group {
                label,
                total,
                collapsed,
                heading_line: before,
                first_row: before,
                shown,
            }],
            gaps: Vec::new(),
            rows: before + shown,
        }
    }

    /// Whether the list is grouped (it has headings).
    pub fn is_grouped(&self) -> bool {
        !self.groups.is_empty()
    }

    /// Whether each line is the row of the same number (no headings, no gaps).
    pub fn is_plain(&self) -> bool {
        self.groups.is_empty() && self.gaps.is_empty()
    }

    /// The groups, in the order shown.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// How many lines the list has: a heading per group, a line per row and gap.
    pub fn line_count(&self) -> usize {
        self.rows + self.groups.len() + self.gaps.len()
    }

    /// What line `line` holds.
    pub fn line(&self, line: usize) -> Line {
        if line >= self.line_count() {
            return Line::Past;
        }
        if !self.is_grouped() {
            return match self.gaps.binary_search(&line) {
                Ok(_) => Line::Gap,
                Err(gaps_above) => Line::Item(line - gaps_above),
            };
        }
        // The last group whose heading is at or above the line; rows above the first heading
        // (search results before "Similar results", [`Arrangement::with_tail_group`]) are on
        // their own lines.
        let Some(at) = self
            .groups
            .partition_point(|g| g.heading_line <= line)
            .checked_sub(1)
        else {
            return Line::Item(line);
        };
        let group = &self.groups[at];
        match line - group.heading_line {
            0 => Line::Heading(at),
            n => Line::Item(group.first_row + n - 1),
        }
    }

    /// The line row `row` is drawn on.
    pub fn line_of_item(&self, row: usize) -> usize {
        if !self.gaps.is_empty() {
            // The gaps with at most `row` items above them.
            let mut above = 0;
            while self.gaps.get(above).is_some_and(|gap| gap - above <= row) {
                above += 1;
            }
            return row + above;
        }
        // Headings at or above it: one per group starting at or before it (an empty group
        // starting exactly there sits above it too).
        row + self.groups.partition_point(|g| g.first_row <= row)
    }

    /// The rows on lines `first..=last` (headings and gaps skipped), first to last.
    pub fn rows_on_lines(&self, first: usize, last: usize) -> Vec<usize> {
        (first..=last)
            .filter_map(|line| match self.line(line) {
                Line::Item(row) => Some(row),
                _ => None,
            })
            .collect()
    }

    /// What a box drawn over lines touches, as rows: `lines` is the box's hit counted in lines
    /// (headings and gaps included); the result keeps its direction. `None` if it touched no items.
    pub fn rows_of_hit(&self, lines: &Hit) -> Option<Hit> {
        let (first, last) = (*lines.items.first()?, *lines.items.last()?);
        let items = self.rows_on_lines(first, last);
        let (top, bottom) = (*items.first()?, *items.last()?);
        let (anchor, cursor) = if lines.anchor <= lines.cursor {
            (top, bottom)
        } else {
            (bottom, top)
        };
        Some(Hit {
            items,
            anchor,
            cursor,
        })
    }

    /// The group holding row `row`, if grouped.
    pub fn group_of_row(&self, row: usize) -> Option<&Group> {
        let at = self.groups.partition_point(|g| g.first_row <= row);
        self.groups[..at]
            .iter()
            .rev()
            .find(|g| g.shown > 0 && row < g.first_row + g.shown)
    }
}

/// Groups `rows` (already sorted and filtered) by `by`: the rows to show, in groups, without the
/// items of the groups named in `collapsed`, and where the headings go. Within a group, items
/// keep their order. Ungrouped, the rows come back as they were.
pub fn arrange(
    rows: Arc<[Entry]>,
    by: GroupBy,
    reverse: bool,
    collapsed: &HashSet<String>,
    namer: &Namer<'_>,
) -> (Arc<[Entry]>, Arrangement) {
    if by == GroupBy::None {
        let count = rows.len();
        return (rows, Arrangement::ungrouped(count));
    }
    // Each item's group, numbered in the order first met, with how many of its items are
    // directly in the folder (the heading's count).
    let mut numbers: HashMap<GroupKey, usize> = HashMap::new();
    let mut found: Vec<(GroupKey, String, Vec<usize>, usize)> = Vec::new();
    let mut last: Option<usize> = None;
    for (i, entry) in rows.iter().enumerate() {
        // An item inside a folder opened in the list (task 9) stays under that folder.
        if let (false, Some(n)) = (entry.is_top_level(), last) {
            found[n].2.push(i);
            continue;
        }
        let (key, label) = GroupKey::of(entry, by, namer);
        let n = *numbers.entry(key.clone()).or_insert_with(|| {
            found.push((key, label, Vec::new(), 0));
            found.len() - 1
        });
        found[n].2.push(i);
        found[n].3 += 1;
        last = Some(n);
    }
    found.sort_by(|a, b| {
        let order = a.0.cmp(&b.0);
        // Folders stay first either way.
        if reverse && a.0.after_folders == b.0.after_folders {
            order.reverse()
        } else {
            order
        }
    });
    let mut shown_rows = Vec::with_capacity(rows.len());
    let mut groups = Vec::with_capacity(found.len());
    for (_, label, members, total) in found {
        let folded = collapsed.contains(&label);
        let first_row = shown_rows.len();
        groups.push(Group {
            heading_line: first_row + groups.len(),
            label,
            total,
            collapsed: folded,
            first_row,
            shown: if folded { 0 } else { members.len() },
        });
        if !folded {
            shown_rows.extend(members.into_iter().map(|i| rows[i].clone()));
        }
    }
    let count = shown_rows.len();
    (
        shown_rows.into(),
        Arrangement {
            groups,
            gaps: Vec::new(),
            rows: count,
        },
    )
}

#[cfg(test)]
mod tests;
