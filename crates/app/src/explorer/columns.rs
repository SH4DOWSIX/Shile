//! The details list's columns: what they're called, how they sort, how wide they are (from the
//! user's [`ColumnLayout`]), how a cell is sized, and the text each shows for an item.

use shile_ui::metrics::dp;
use std::time::SystemTime;

use gpui::Rems;
use shile_core::columns::{self as layout, ColumnId, ColumnLayout};
use shile_core::format::{self, LocalTime};
use shile_core::sort::SortKey;
use shile_core::{Entry, EntryKind};
use shile_ui::metrics;

use crate::strings;

/// One column of the details list, as laid out now.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    /// Which column.
    pub id: ColumnId,
    /// What it sorts by.
    pub key: SortKey,
    /// Header text.
    pub label: &'static str,
    /// Its width (the layout's design pixels, so it follows the UI scale), or `None` to take
    /// the remaining space (the Name column).
    pub width: Option<Rems>,
    /// Right-aligned: Size, when it sits after Name (see [`laid_out`]).
    pub align_right: bool,
    /// The first click on its header sorts descending (newest / largest first).
    pub starts_descending: bool,
}

impl Column {
    fn new(id: ColumnId, width: Option<f32>, after_name: bool) -> Self {
        // Numbers line up on the right, as in Explorer, but only to the right of the names: moved
        // in front of them, Size hugs the left like everything else there.
        let align_right = id == ColumnId::Size && after_name;
        Self {
            id,
            key: id.sort_key(),
            label: label(id),
            width: width.map(dp),
            align_right,
            starts_descending: id.sort_key().starts_descending(),
        }
    }
}

/// A column's heading (also its name in menus).
pub fn label(id: ColumnId) -> &'static str {
    match id {
        ColumnId::Name => strings::COLUMN_NAME,
        ColumnId::Modified => strings::COLUMN_MODIFIED,
        ColumnId::Type => strings::COLUMN_TYPE,
        ColumnId::Size => strings::COLUMN_SIZE,
        ColumnId::Created => strings::COLUMN_CREATED,
        ColumnId::Extension => strings::COLUMN_EXTENSION,
        ColumnId::Attributes => strings::COLUMN_ATTRIBUTES,
        ColumnId::Folder => strings::COLUMN_FOLDER,
    }
}

/// The columns of `layout`, left to right.
pub fn laid_out(layout: &ColumnLayout) -> Vec<Column> {
    let mut after_name = false;
    layout
        .columns()
        .iter()
        .map(|spec| {
            let column = Column::new(spec.id, spec.width, after_name);
            after_name |= spec.id == ColumnId::Name;
            column
        })
        .collect()
}

/// The minimum width of the Name column.
pub const NAME_MIN_WIDTH: Rems = dp(layout::NAME_MIN_WIDTH);

/// The narrowest the list can be with every column of `layout` fully showing (and the empty
/// strip after them).
pub fn min_list_width(layout: &ColumnLayout) -> Rems {
    dp(layout.min_width()) + row_sides()
}

/// The room a row's sides take: its padding at both ends and the empty strip after the last
/// column.
pub fn row_sides() -> Rems {
    metrics::ROW_PADDING_X * 2. + metrics::LIST_SPARE_RIGHT
}

/// Gives a cell (header or row) its column's width; the Name column takes the room left.
pub fn sized<E: gpui::Styled>(column: Column, element: E) -> E {
    let element = element.h_full().overflow_hidden();
    match column.width {
        Some(width) => element.flex_none().w(width),
        None => element.flex_1().min_w(NAME_MIN_WIDTH),
    }
}

/// Lines up a cell's content: centred vertically, a gap before every column but the first
/// (`first`), and numbers to the right.
pub fn aligned<E: gpui::Styled>(column: Column, first: bool, element: E) -> E {
    let element = element.flex().items_center();
    let element = if first { element } else { element.pl(dp(12.)) };
    if column.align_right {
        element.justify_end()
    } else {
        element
    }
}

/// The Type column's text.
pub fn type_label(entry: &Entry) -> String {
    match entry.kind {
        EntryKind::Dir => strings::TYPE_FOLDER.to_owned(),
        EntryKind::Link if entry.opens_as_folder() => strings::TYPE_FOLDER_LINK.to_owned(),
        EntryKind::Link => strings::TYPE_LINK.to_owned(),
        EntryKind::File => match entry.extension() {
            "" => strings::TYPE_FILE.to_owned(),
            ext if ext.eq_ignore_ascii_case("lnk") => strings::TYPE_SHORTCUT.to_owned(),
            ext => strings::type_file_with_extension(ext),
        },
    }
}

/// The Size column's text: empty for folders and links.
pub fn size_label(entry: &Entry) -> String {
    if entry.kind == EntryKind::File {
        format::size(entry.size)
    } else {
        String::new()
    }
}

/// The Extension column's text: files' only, as written in the name ("JPG").
pub fn extension_label(entry: &Entry) -> String {
    if entry.kind == EntryKind::File {
        entry.extension().to_owned()
    } else {
        String::new()
    }
}

/// The Attributes column's text ("HSA").
pub fn attributes_label(entry: &Entry) -> String {
    entry.attributes.letters()
}

/// "Now", taken once per redraw so every row's relative date agrees.
#[derive(Clone, Copy)]
pub struct Now {
    at: SystemTime,
    local: Option<LocalTime>,
}

impl Now {
    /// The current moment.
    pub fn take() -> Self {
        let at = SystemTime::now();
        Self {
            at,
            local: shile_platform::time::local_time(at),
        }
    }
}

/// The Date modified column's text.
pub fn modified_label(entry: &Entry, now: Now) -> String {
    entry
        .modified
        .map(|modified| time_label(modified, now))
        .unwrap_or_default()
}

/// The Date created column's text.
pub fn created_label(entry: &Entry, now: Now) -> String {
    entry
        .created
        .map(|created| time_label(created, now))
        .unwrap_or_default()
}

/// A moment written the way the Date modified column writes it ("5 min ago", "Yesterday, 09:10").
pub fn time_label(modified: SystemTime, now: Now) -> String {
    let Some(now_local) = now.local else {
        return String::new();
    };
    let Some(local) = shile_platform::time::local_time(modified) else {
        return String::new();
    };
    let seconds_ago = match now.at.duration_since(modified) {
        Ok(ago) => i64::try_from(ago.as_secs()).unwrap_or(i64::MAX),
        Err(ahead) => -i64::try_from(ahead.duration().as_secs()).unwrap_or(i64::MAX),
    };
    format::modified(local, now_local, seconds_ago)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_labels() {
        assert_eq!(type_label(&Entry::dir("x")), "Folder");
        assert_eq!(type_label(&Entry::file("a.pdf", 1)), "PDF file");
        assert_eq!(type_label(&Entry::file("README", 1)), "File");
        assert_eq!(type_label(&Entry::file("Game.LNK", 1)), "Shortcut");
        let mut link = Entry::dir("Docs");
        link.kind = EntryKind::Link;
        assert_eq!(type_label(&link), "Folder link");
    }

    #[test]
    fn min_list_width_adds_up_the_columns() {
        // In real pixels at 100 %: the columns plus the row's padding at both ends and the empty
        // strip at the right.
        let at_normal =
            |layout: &ColumnLayout| f32::from(metrics::Scaled::at(1.0).px(min_list_width(layout)));
        let layout = ColumnLayout::default();
        assert!((at_normal(&layout) - (200. + 32. + 64. + 170. + 140. + 100.)).abs() < 0.01);
        let wider = layout.resized(0, -30., 2000.);
        assert!((at_normal(&wider) - (200. + 32. + 64. + 200. + 140. + 100.)).abs() < 0.01);
    }

    #[test]
    fn columns_follow_the_layout() {
        let layout = ColumnLayout::default().moved(3, 0);
        let columns = laid_out(&layout);
        assert_eq!(columns[0].key, SortKey::Size);
        assert!(columns[0].starts_descending);
        assert_eq!(columns[0].width, Some(dp(100.)));
        assert_eq!(columns[1].width, None, "Name fills the room");
    }

    #[test]
    fn size_aligns_right_only_after_the_name() {
        let size = |layout: &ColumnLayout| {
            laid_out(layout)
                .into_iter()
                .find(|c| c.key == SortKey::Size)
                .map(|c| c.align_right)
        };
        let layout = ColumnLayout::default();
        assert_eq!(size(&layout), Some(true), "default: Size at the end");
        assert_eq!(size(&layout.moved(3, 0)), Some(false), "moved before Name");
        assert!(
            laid_out(&layout)
                .iter()
                .all(|c| c.key == SortKey::Size || !c.align_right)
        );
    }

    #[test]
    fn sizes_only_for_files() {
        assert_eq!(size_label(&Entry::dir("x")), "");
        assert_eq!(size_label(&Entry::file("a", 2048)), "2.0 KB");
    }

    #[test]
    fn extensions_only_for_files() {
        assert_eq!(extension_label(&Entry::file("Photo.JPG", 1)), "JPG");
        assert_eq!(extension_label(&Entry::dir("v1.2")), "");
        assert_eq!(extension_label(&Entry::file("README", 1)), "");
    }

    #[test]
    fn every_column_has_a_heading() {
        let headings: std::collections::HashSet<_> = ColumnId::ALL.map(label).into();
        assert_eq!(headings.len(), ColumnId::ALL.len());
        let created = laid_out(&ColumnLayout::default().with_shown(ColumnId::Created, true));
        assert_eq!(
            created.last().map(|c| c.label),
            Some(strings::COLUMN_CREATED)
        );
        assert!(created.last().is_some_and(|c| c.starts_descending));
    }
}
