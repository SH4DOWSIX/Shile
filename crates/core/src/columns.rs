//! The details list's column layout: which columns show, in what order, and how wide they are.
//!
//! Some columns (Date created, Extension, Attributes) start hidden; any but Name can be shown or
//! hidden. A shown column joins at the right-hand end; a hidden one keeps its width for next time.
//!
//! The Name column has no width of its own: it takes whatever room the others leave, never less
//! than [`NAME_MIN_WIDTH`]. Every other column has a width the user can drag, kept between
//! [`MIN_WIDTH`] and [`MAX_WIDTH`]. The layout is saved in the settings file; reading it is
//! forgiving (unknown or repeated columns are dropped, missing ones come back as they start, bad widths
//! reset).
//!
//! Widths are logical pixels as plain `f32`, so this stays free of UI types.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::sort::SortKey;

/// The narrowest the Name column gets.
pub const NAME_MIN_WIDTH: f32 = 200.;
/// The narrowest any other column can be dragged.
pub const MIN_WIDTH: f32 = 60.;
/// The widest any other column can be dragged.
pub const MAX_WIDTH: f32 = 800.;

/// One of the details list's columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnId {
    /// Icon and name; fills the remaining room.
    Name,
    /// Date modified.
    Modified,
    /// Type ("PDF file", "Folder").
    Type,
    /// Size (files only).
    Size,
    /// Date created (hidden at first).
    Created,
    /// The file name extension (hidden at first).
    Extension,
    /// Attribute letters, "RHSA" (hidden at first).
    Attributes,
    /// Where a search result is (Phase 5 task 3). Not one of [`ColumnId::ALL`]: never part of a
    /// folder's saved layout, only added while search results show ([`ColumnLayout::with_folder`]).
    Folder,
}

impl ColumnId {
    /// Every column, in the default order (as in Explorer), the ones hidden at first last.
    pub const ALL: [ColumnId; 7] = [
        Self::Name,
        Self::Modified,
        Self::Type,
        Self::Size,
        Self::Created,
        Self::Extension,
        Self::Attributes,
    ];

    /// Whether a fresh layout shows it.
    pub const fn shown_at_first(self) -> bool {
        !matches!(self, Self::Created | Self::Extension | Self::Attributes)
    }

    /// Where it sits in [`ColumnId::ALL`] (hidden columns are kept in this order).
    fn rank(self) -> usize {
        Self::ALL.iter().position(|&id| id == self).unwrap_or(0)
    }

    /// What clicking its header sorts by.
    pub fn sort_key(self) -> SortKey {
        match self {
            Self::Name => SortKey::Name,
            Self::Modified => SortKey::Modified,
            Self::Type => SortKey::Type,
            Self::Size => SortKey::Size,
            Self::Created => SortKey::Created,
            Self::Extension => SortKey::Extension,
            Self::Attributes => SortKey::Attributes,
            // Not sorted by (its heading doesn't sort); the names stand in.
            Self::Folder => SortKey::Name,
        }
    }

    /// Its width in a fresh layout, or `None` for the Name column (which fills the room left).
    pub fn default_width(self) -> Option<f32> {
        match self {
            Self::Name => None,
            Self::Modified => Some(170.),
            Self::Type => Some(140.),
            Self::Size => Some(100.),
            Self::Created => Some(170.),
            Self::Extension | Self::Attributes => Some(110.),
            Self::Folder => Some(220.),
        }
    }
}

/// One column in a layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnSpec {
    /// Which column.
    pub id: ColumnId,
    /// Its width; `None` only for the Name column.
    pub width: Option<f32>,
}

/// The columns in display order, with their widths. Holds each column exactly once, either shown
/// or hidden; Name is always shown.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnLayout {
    /// Shown, left to right.
    columns: Vec<ColumnSpec>,
    /// Hidden, in [`ColumnId::ALL`] order (so equal layouts compare equal).
    hidden: Vec<ColumnSpec>,
}

impl Default for ColumnLayout {
    fn default() -> Self {
        let spec = |id: ColumnId| ColumnSpec {
            id,
            width: id.default_width(),
        };
        let (shown, hidden): (Vec<_>, Vec<_>) = ColumnId::ALL
            .into_iter()
            .partition(|id| id.shown_at_first());
        Self {
            columns: shown.into_iter().map(spec).collect(),
            hidden: hidden.into_iter().map(spec).collect(),
        }
    }
}

// Widths are always finite (clamped on every way in), so equality is a true equivalence.
impl Eq for ColumnLayout {}

impl ColumnLayout {
    /// The shown columns, left to right. Column numbers elsewhere (`boundary`, `from`, `to`)
    /// count these.
    pub fn columns(&self) -> &[ColumnSpec] {
        &self.columns
    }

    /// Whether `id` is shown.
    pub fn is_shown(&self, id: ColumnId) -> bool {
        self.columns.iter().any(|c| c.id == id)
    }

    /// This layout with `id` shown (at the right-hand end, with the width it had) or hidden.
    /// Name can't be hidden.
    pub fn with_shown(&self, id: ColumnId, show: bool) -> Self {
        let mut layout = self.clone();
        if show == self.is_shown(id) || (!show && id == ColumnId::Name) {
            return layout;
        }
        if show {
            if let Some(i) = layout.hidden.iter().position(|c| c.id == id) {
                let spec = layout.hidden.remove(i);
                layout.columns.push(spec);
            }
        } else if let Some(i) = layout.columns.iter().position(|c| c.id == id) {
            let spec = layout.columns.remove(i);
            layout.hide(spec);
        }
        layout
    }

    /// Puts `spec` among the hidden columns, keeping their order.
    fn hide(&mut self, spec: ColumnSpec) {
        let at = self
            .hidden
            .iter()
            .position(|c| c.id.rank() > spec.id.rank())
            .unwrap_or(self.hidden.len());
        self.hidden.insert(at, spec);
    }

    /// Where the Name column is.
    fn name_index(&self) -> usize {
        self.columns
            .iter()
            .position(|c| c.id == ColumnId::Name)
            .unwrap_or(0)
    }

    /// The total width of the columns other than Name.
    pub fn fixed_width(&self) -> f32 {
        self.columns.iter().filter_map(|c| c.width).sum()
    }

    /// The narrowest the list can be with every column fully showing (not counting padding).
    pub fn min_width(&self) -> f32 {
        NAME_MIN_WIDTH + self.fixed_width()
    }

    /// Which column a drag on `boundary` (the edge between column `boundary` and the next one)
    /// resizes, and whether moving right makes it wider (`true`) or narrower.
    ///
    /// The Name column takes up the slack, so the boundary only follows the mouse if the column
    /// resized is the one on the far side from Name: left of Name, the column to the boundary's
    /// left; at or right of Name, the column to its right.
    fn resized_by(&self, boundary: usize) -> Option<(usize, bool)> {
        if boundary + 1 >= self.columns.len() {
            return None;
        }
        Some(if boundary < self.name_index() {
            (boundary, true)
        } else {
            (boundary + 1, false)
        })
    }

    /// This layout with `boundary` dragged `dx` pixels (negative = left), as a drag in progress
    /// computes it from the layout at the drag's start. `room` is the width available to all the
    /// columns: no column grows so far that Name would drop below [`NAME_MIN_WIDTH`] (unless the
    /// room was already too small, in which case a column can only shrink).
    pub fn resized(&self, boundary: usize, dx: f32, room: f32) -> Self {
        let mut layout = self.clone();
        let Some((index, grows_right)) = self.resized_by(boundary) else {
            return layout;
        };
        let Some(old) = self.columns[index].width else {
            return layout;
        };
        let wanted = if grows_right { old + dx } else { old - dx };
        let spare = (room - self.min_width()).max(0.);
        // Never below the current width, so a cramped list can't make a column jump narrower.
        let widest = (old + spare).min(MAX_WIDTH).max(old);
        let width = if wanted.is_finite() {
            wanted.clamp(MIN_WIDTH, widest)
        } else {
            old
        };
        layout.columns[index].width = Some(width);
        layout
    }

    /// This layout with the column resized by `boundary` back at its default width.
    pub fn reset_at(&self, boundary: usize) -> Self {
        let mut layout = self.clone();
        if let Some((index, _)) = self.resized_by(boundary) {
            let spec = &mut layout.columns[index];
            spec.width = spec.id.default_width();
        }
        layout
    }

    /// This layout with the column at `from` moved to `to`. Dropped on a column to its right, it
    /// lands just after that column; dropped on one to its left, just before it.
    pub fn moved(&self, from: usize, to: usize) -> Self {
        let mut layout = self.clone();
        if from < layout.columns.len() && to < layout.columns.len() && from != to {
            let spec = layout.columns.remove(from);
            layout.columns.insert(to, spec);
        }
        layout
    }

    /// This layout with the Folder column (search results) just after Name, `width` wide.
    pub fn with_folder(&self, width: f32) -> Self {
        let mut layout = self.clone();
        let at = layout.name_index() + 1;
        let width = if width.is_finite() {
            width.clamp(MIN_WIDTH, MAX_WIDTH)
        } else {
            ColumnId::Folder.default_width().unwrap_or(MIN_WIDTH)
        };
        layout.columns.insert(
            at,
            ColumnSpec {
                id: ColumnId::Folder,
                width: Some(width),
            },
        );
        layout
    }

    /// This layout without the Folder column, and that column's width if it had it: what a
    /// resize or move made while search results showed leaves for the folder to remember.
    pub fn without_folder(&self) -> (Self, Option<f32>) {
        let mut layout = self.clone();
        let width = layout
            .columns
            .iter()
            .position(|c| c.id == ColumnId::Folder)
            .and_then(|i| layout.columns.remove(i).width);
        (layout, width)
    }

    /// Builds a layout from stored entries, keeping what makes sense: unknown or repeated columns
    /// are dropped, bad widths take the default, and missing columns are added as they start
    /// (shown at the end, or hidden).
    fn from_stored(stored: &[serde_json::Value]) -> Self {
        let mut layout = Self {
            columns: Vec::with_capacity(ColumnId::ALL.len()),
            hidden: Vec::new(),
        };
        let known = |layout: &Self, id| {
            layout
                .columns
                .iter()
                .chain(&layout.hidden)
                .any(|c: &ColumnSpec| c.id == id)
        };
        for value in stored {
            let Some(id) = value
                .get("id")
                .and_then(|id| ColumnId::deserialize(id).ok())
            else {
                continue;
            };
            // Repeated, or never stored (the Folder column).
            if known(&layout, id) || !ColumnId::ALL.contains(&id) {
                continue;
            }
            let width = id.default_width().map(|default| {
                value
                    .get("width")
                    .and_then(serde_json::Value::as_f64)
                    .map(|w| w as f32)
                    .filter(|w| w.is_finite())
                    .map_or(default, |w| w.clamp(MIN_WIDTH, MAX_WIDTH))
            });
            let hidden = value.get("hidden").and_then(serde_json::Value::as_bool) == Some(true);
            let spec = ColumnSpec { id, width };
            if hidden && id != ColumnId::Name {
                layout.hide(spec);
            } else {
                layout.columns.push(spec);
            }
        }
        for id in ColumnId::ALL {
            if !known(&layout, id) {
                let spec = ColumnSpec {
                    id,
                    width: id.default_width(),
                };
                if id.shown_at_first() {
                    layout.columns.push(spec);
                } else {
                    layout.hide(spec);
                }
            }
        }
        layout
    }
}

/// How one column is written in the settings file: `{"id":"modified","width":170}`, with
/// `"hidden":true` for a hidden one. Shown columns come first, in order.
#[derive(Serialize)]
struct StoredColumn {
    id: ColumnId,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
}

impl Serialize for ColumnLayout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let stored = |hidden: bool| {
            move |c: &ColumnSpec| StoredColumn {
                id: c.id,
                width: c.width,
                hidden,
            }
        };
        serializer.collect_seq(
            self.columns
                .iter()
                .map(stored(false))
                .chain(self.hidden.iter().map(stored(true))),
        )
    }
}

impl<'de> Deserialize<'de> for ColumnLayout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = Vec::<serde_json::Value>::deserialize(deserializer)?;
        Ok(Self::from_stored(&stored))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(layout: &ColumnLayout) -> Vec<ColumnId> {
        layout.columns().iter().map(|c| c.id).collect()
    }

    fn width(layout: &ColumnLayout, id: ColumnId) -> Option<f32> {
        layout
            .columns()
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.width)
    }

    const ROOM: f32 = 2000.;

    #[test]
    fn default_is_explorers_order() {
        let layout = ColumnLayout::default();
        assert_eq!(ids(&layout), ColumnId::ALL[..4]);
        assert_eq!(layout.fixed_width(), 410.);
        assert_eq!(layout.min_width(), 610.);
    }

    #[test]
    fn right_of_name_the_column_after_the_boundary_resizes() {
        // Name | Modified | Type | Size: dragging the Name|Modified edge left widens Modified.
        let layout = ColumnLayout::default().resized(0, -30., ROOM);
        assert_eq!(width(&layout, ColumnId::Modified), Some(200.));
        // Dragging the Modified|Type edge right narrows Type.
        let layout = ColumnLayout::default().resized(1, 40., ROOM);
        assert_eq!(width(&layout, ColumnId::Type), Some(100.));
        assert_eq!(width(&layout, ColumnId::Modified), Some(170.));
    }

    #[test]
    fn left_of_name_the_column_before_the_boundary_resizes() {
        // Size | Name | Modified | Type: dragging the Size|Name edge right widens Size.
        let layout = ColumnLayout::default().moved(3, 0);
        assert_eq!(ids(&layout)[0], ColumnId::Size);
        let layout = layout.resized(0, 25., ROOM);
        assert_eq!(width(&layout, ColumnId::Size), Some(125.));
    }

    #[test]
    fn there_is_no_boundary_after_the_last_column() {
        let layout = ColumnLayout::default();
        assert_eq!(layout.resized(3, 50., ROOM), layout);
        assert_eq!(layout.resized(99, 50., ROOM), layout);
    }

    #[test]
    fn widths_stay_within_limits() {
        let layout = ColumnLayout::default();
        let narrow = layout.resized(2, 1000., ROOM);
        assert_eq!(width(&narrow, ColumnId::Size), Some(MIN_WIDTH));
        let wide = layout.resized(2, -5000., 10_000.);
        assert_eq!(width(&wide, ColumnId::Size), Some(MAX_WIDTH));
        assert_eq!(layout.resized(2, f32::NAN, ROOM), layout);
    }

    #[test]
    fn a_column_cannot_squeeze_name_below_its_minimum() {
        // Room 700: columns need 610, so Size can grow by 90 at most.
        let layout = ColumnLayout::default().resized(2, -500., 700.);
        assert_eq!(width(&layout, ColumnId::Size), Some(190.));
    }

    #[test]
    fn in_a_cramped_list_columns_can_still_shrink_but_not_grow() {
        let layout = ColumnLayout::default();
        assert_eq!(layout.resized(2, -50., 300.), layout, "no growing");
        let smaller = layout.resized(2, 30., 300.);
        assert_eq!(width(&smaller, ColumnId::Size), Some(70.));
    }

    #[test]
    fn reset_puts_back_the_default_width() {
        let layout = ColumnLayout::default().resized(0, -80., ROOM);
        assert_eq!(width(&layout, ColumnId::Modified), Some(250.));
        assert_eq!(layout.reset_at(0), ColumnLayout::default());
    }

    #[test]
    fn moving_lands_beside_the_target() {
        let layout = ColumnLayout::default();
        use ColumnId::*;
        // Name dropped on Type (to its right): after Type.
        assert_eq!(ids(&layout.moved(0, 2)), [Modified, Type, Name, Size]);
        // Size dropped on Modified (to its left): before Modified.
        assert_eq!(ids(&layout.moved(3, 1)), [Name, Size, Modified, Type]);
        assert_eq!(layout.moved(1, 1), layout);
        assert_eq!(layout.moved(1, 9), layout);
        // Widths travel with their column.
        let moved = layout.resized(2, -20., ROOM).moved(3, 0);
        assert_eq!(width(&moved, Size), Some(120.));
    }

    #[test]
    fn saves_and_reads_back() {
        let layout = ColumnLayout::default().resized(0, -30., ROOM).moved(3, 1);
        let json = serde_json::to_string(&layout).unwrap_or_default();
        assert_eq!(
            json,
            concat!(
                r#"[{"id":"name"},{"id":"size","width":100.0},{"id":"modified","width":200.0},"#,
                r#"{"id":"type","width":140.0},{"id":"created","width":170.0,"hidden":true},"#,
                r#"{"id":"extension","width":110.0,"hidden":true},"#,
                r#"{"id":"attributes","width":110.0,"hidden":true}]"#
            )
        );
        assert_eq!(
            serde_json::from_str::<ColumnLayout>(&json).ok(),
            Some(layout)
        );
    }

    #[test]
    fn reading_is_forgiving() {
        let layout: ColumnLayout = serde_json::from_str(
            r#"[{"id":"type","width":"wide"},{"id":"tags","width":90},{"id":"size","width":5},
                {"id":"type","width":300},42,{"id":"size","width":1e9}]"#,
        )
        .unwrap_or_default();
        use ColumnId::*;
        assert_eq!(ids(&layout), [Type, Size, Name, Modified]);
        assert_eq!(width(&layout, Type), Some(140.), "bad width → default");
        assert_eq!(
            width(&layout, Size),
            Some(MIN_WIDTH),
            "clamped; repeat ignored"
        );
        assert_eq!(width(&layout, Modified), Some(170.));
        assert_eq!(width(&layout, Name), None);

        let empty: ColumnLayout = serde_json::from_str("[]").unwrap_or_default();
        assert_eq!(empty, ColumnLayout::default());
    }

    #[test]
    fn layouts_saved_before_the_new_columns_read_as_before() {
        let old: ColumnLayout = serde_json::from_str(
            r#"[{"id":"name"},{"id":"modified","width":170},{"id":"type","width":140},
                {"id":"size","width":100}]"#,
        )
        .unwrap_or_default();
        assert_eq!(old, ColumnLayout::default());
    }

    #[test]
    fn columns_show_at_the_end_and_hide_keeping_their_width() {
        use ColumnId::*;
        let layout = ColumnLayout::default().with_shown(Attributes, true);
        assert_eq!(ids(&layout), [Name, Modified, Type, Size, Attributes]);
        assert_eq!(layout.fixed_width(), 520.);
        // Widen it, hide it, show it again: the width came back.
        let wider = layout.resized(3, -40., ROOM);
        assert_eq!(width(&wider, Attributes), Some(150.));
        let hidden = wider.with_shown(Attributes, false);
        assert!(!hidden.is_shown(Attributes));
        assert_eq!(ids(&hidden), [Name, Modified, Type, Size]);
        assert_eq!(
            width(&hidden.with_shown(Attributes, true), Attributes),
            Some(150.)
        );
        // Hiding and showing in another order still compares equal to the start.
        let shuffled = ColumnLayout::default()
            .with_shown(Extension, true)
            .with_shown(Created, true)
            .with_shown(Extension, false)
            .with_shown(Created, false);
        assert_eq!(shuffled, ColumnLayout::default());
        // Name always shows; asking twice changes nothing.
        let layout = ColumnLayout::default();
        assert_eq!(layout.with_shown(Name, false), layout);
        assert_eq!(layout.with_shown(Size, true), layout);
        assert_eq!(ids(&layout.with_shown(Size, false)), [Name, Modified, Type]);
    }

    #[test]
    fn hidden_columns_save_and_read_back() {
        use ColumnId::*;
        let layout = ColumnLayout::default()
            .with_shown(Created, true)
            .with_shown(Type, false);
        let json = serde_json::to_string(&layout).unwrap_or_default();
        let back: ColumnLayout = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(back, layout);
        assert_eq!(ids(&back), [Name, Modified, Size, Created]);
        // A stored "hidden" Name is shown anyway.
        let stubborn: ColumnLayout =
            serde_json::from_str(r#"[{"id":"name","hidden":true}]"#).unwrap_or_default();
        assert!(stubborn.is_shown(Name));
    }

    #[test]
    fn the_folder_column_comes_and_goes_without_being_kept() {
        let layout = ColumnLayout::default();
        let searching = layout.with_folder(250.);
        assert_eq!(searching.columns()[1].id, ColumnId::Folder);
        assert_eq!(searching.columns()[1].width, Some(250.));
        // A drag on the edge right of Name resizes the Folder column there.
        let resized = searching.resized(0, -30., 2000.);
        let (kept, width) = resized.without_folder();
        assert_eq!(kept, layout);
        assert_eq!(width, Some(280.));
        // Never read back from a settings file.
        let stored: ColumnLayout =
            serde_json::from_str(r#"[{"id":"name"},{"id":"folder","width":300}]"#).unwrap();
        assert!(!stored.is_shown(ColumnId::Folder));
        assert_eq!(stored, ColumnLayout::default());
    }
}
