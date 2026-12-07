//! Sorting of folder listings: folders first, then names in natural order the way Explorer
//! sorts them (`file2` before `file10`, case-insensitive).

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::entry::{Entry, EntryKind};

/// Which column a listing is sorted by. Stored by name (`"modified"`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    /// Name, natural order.
    #[default]
    Name,
    /// Size in bytes (folders by their measured sizes, see [`SortOrder::sort_measured`]; unmeasured
    /// ones keep name order among themselves).
    Size,
    /// Last modified time.
    Modified,
    /// Extension, then name.
    Type,
    /// When the item was created.
    Created,
    /// The extension alone (the same order as Type for now; Type may later sort by its
    /// description).
    Extension,
    /// Attribute letters as text ("A" before "HSA" before "R").
    Attributes,
}

impl SortKey {
    /// Every key, in the order the sort menu lists them.
    pub const ALL: [SortKey; 7] = [
        Self::Name,
        Self::Modified,
        Self::Created,
        Self::Type,
        Self::Extension,
        Self::Size,
        Self::Attributes,
    ];

    /// Whether sorting by this key starts newest / largest first, as in Explorer.
    pub const fn starts_descending(self) -> bool {
        matches!(self, Self::Modified | Self::Created | Self::Size)
    }
}

/// Compares two names the way Explorer does: runs of digits compare as numbers, everything else
/// case-insensitively. Ties fall back to a plain comparison so the order is total and stable.
///
/// Allocation-free and byte-based for ASCII (nearly every file name), falling back to full
/// Unicode lowercase comparison only for non-ASCII characters. Sorting 100,000 names is on the
/// hot path of opening a big folder, so this matters.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while let (Some(&cx), Some(&cy)) = (x.get(i), y.get(j)) {
        let ord = if cx.is_ascii_digit() && cy.is_ascii_digit() {
            // Compare digit runs as numbers without parsing (no overflow): strip leading zeros,
            // then the longer run is bigger, then digit by digit. "007" and "7" tie here.
            let (ri, rj) = (digit_run(x, i), digit_run(y, j));
            let (tx, ty) = (trim_zeros(&x[i..ri]), trim_zeros(&y[j..rj]));
            (i, j) = (ri, rj);
            tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty))
        } else if cx.is_ascii() && cy.is_ascii() {
            i += 1;
            j += 1;
            cx.to_ascii_lowercase().cmp(&cy.to_ascii_lowercase())
        } else {
            // `i` and `j` always sit on character boundaries: only whole characters are skipped.
            let (Some(ca), Some(cb)) = (a[i..].chars().next(), b[j..].chars().next()) else {
                break;
            };
            i += ca.len_utf8();
            j += cb.len_utf8();
            ca.to_lowercase().cmp(cb.to_lowercase())
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    // One name is a prefix of the other: the shorter comes first. Full ties fall back to a
    // plain comparison so the order is total ("A" vs "a", "07" vs "7").
    (x.len() - i).cmp(&(y.len() - j)).then_with(|| a.cmp(b))
}

/// End of the run of ASCII digits starting at `start`.
fn digit_run(s: &[u8], start: usize) -> usize {
    s[start..]
        .iter()
        .position(|c| !c.is_ascii_digit())
        .map_or(s.len(), |n| start + n)
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let first = digits
        .iter()
        .position(|&c| c != b'0')
        .unwrap_or(digits.len());
    &digits[first..]
}

/// Measured folder sizes, for sorting by size (Phase 4 task 7): each folder's name, in lowercase,
/// and how many bytes it holds. Folders not in it sort as empty.
pub type FolderBytes = HashMap<String, u64>;

/// An entry and the size it sorts by: its own for a file, its measured one for a folder.
struct Sized<'a> {
    entry: &'a Entry,
    size: u64,
}

impl<'a> Sized<'a> {
    fn own(entry: &'a Entry) -> Self {
        Self {
            entry,
            size: entry.size,
        }
    }
}

/// Compares two entries by `key` alone (no tie-break, except that names never tie).
fn by_key(a: &Sized, b: &Sized, key: SortKey) -> Ordering {
    let (sa, sb) = (a.size, b.size);
    let (a, b) = (a.entry, b.entry);
    match key {
        SortKey::Name => natural_cmp(&a.name, &b.name),
        SortKey::Size => sa.cmp(&sb),
        SortKey::Modified => a.modified.cmp(&b.modified),
        SortKey::Type | SortKey::Extension => natural_cmp(a.extension(), b.extension()),
        SortKey::Created => a.created.cmp(&b.created),
        SortKey::Attributes => a
            .attributes
            .letter_bytes()
            .cmp(&b.attributes.letter_bytes()),
    }
}

/// Compares two entries in `order`: folders always first, then the column, then the second
/// column (if any, in its own direction), then the name in the first column's direction.
pub fn compare(a: &Entry, b: &Entry, order: SortOrder) -> Ordering {
    compare_sized(&Sized::own(a), &Sized::own(b), order)
}

/// [`compare`], with each entry's size to sort by given beside it.
fn compare_sized(sa: &Sized, sb: &Sized, order: SortOrder) -> Ordering {
    let (a, b) = (sa.entry, sb.entry);
    let folders_first = b.opens_as_folder().cmp(&a.opens_as_folder());
    if folders_first != Ordering::Equal {
        return folders_first;
    }
    let directed = |ord: Ordering, descending: bool| if descending { ord.reverse() } else { ord };
    directed(by_key(sa, sb, order.key), order.descending)
        .then_with(|| {
            order.then.map_or(Ordering::Equal, |then| {
                directed(by_key(sa, sb, then.key), then.descending)
            })
        })
        .then_with(|| directed(natural_cmp(&a.name, &b.name), order.descending))
}

/// A second column to sort by where the first one ties (Shift+click a heading).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThenBy {
    /// The column.
    pub key: SortKey,
    /// Largest / newest / Z first.
    #[serde(default)]
    pub descending: bool,
}

/// A full sort order: which column, which way, and optionally a second column. Stored as
/// `{"key":"modified","descending":true}`, with `"then":{"key":"size",...}` when there is a
/// second column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortOrder {
    /// The column.
    pub key: SortKey,
    /// Largest / newest / Z first.
    #[serde(default)]
    pub descending: bool,
    /// The second column, if the user chose one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<ThenBy>,
}

impl SortOrder {
    /// One column, one direction, no second column.
    pub const fn new(key: SortKey, descending: bool) -> Self {
        Self {
            key,
            descending,
            then: None,
        }
    }

    /// The order after a click on `key`'s heading. `starts_descending` is the column's natural
    /// first direction (newest / largest first).
    ///
    /// A plain click on the sorting column reverses it (keeping any second column); on another
    /// column it sorts by that one alone. With Shift (`second`), the click sets the *second*
    /// column instead: a new one starts in its natural direction, the current second one
    /// reverses, and the first column behaves as a plain click.
    pub fn clicked(self, key: SortKey, starts_descending: bool, second: bool) -> Self {
        if key == self.key {
            return Self {
                descending: !self.descending,
                ..self
            };
        }
        if !second {
            return Self::new(key, starts_descending);
        }
        let then = match self.then {
            Some(then) if then.key == key => ThenBy {
                key,
                descending: !then.descending,
            },
            _ => ThenBy {
                key,
                descending: starts_descending,
            },
        };
        Self {
            then: Some(then),
            ..self
        }
    }

    /// The order after choosing `key` from the sort menu: the key already sorted by stays as it
    /// is; another one sorts by it alone, in its natural first direction.
    pub fn chosen(self, key: SortKey) -> Self {
        if key == self.key {
            self
        } else {
            Self::new(key, key.starts_descending())
        }
    }

    /// This order turned the given way (any second column keeps its own direction).
    pub fn with_descending(self, descending: bool) -> Self {
        Self { descending, ..self }
    }

    /// Sorts a listing in place in this order.
    pub fn sort(self, entries: &mut [Entry]) {
        // The order is total (`compare` never calls two different entries equal unless they are
        // identical), so the faster unstable sort gives the same result as a stable one.
        entries.sort_unstable_by(|a, b| compare(a, b, self));
    }

    /// Whether this order looks at sizes (first or second column).
    pub fn uses_size(self) -> bool {
        self.key == SortKey::Size || self.then.is_some_and(|t| t.key == SortKey::Size)
    }

    /// Sorts a listing in place in this order, folders by their measured sizes in `folders`
    /// (a folder that isn't there, and every link, sorts as empty).
    pub fn sort_measured(self, entries: &mut Vec<Entry>, folders: &FolderBytes) {
        if folders.is_empty() || !self.uses_size() {
            return self.sort(entries);
        }
        let sizes: Vec<u64> = entries
            .iter()
            .map(|e| {
                if e.kind == EntryKind::Dir {
                    folders.get(&e.name.to_lowercase()).copied().unwrap_or(0)
                } else {
                    e.size
                }
            })
            .collect();
        let mut at: Vec<usize> = (0..entries.len()).collect();
        let sized = |i: usize| Sized {
            entry: &entries[i],
            size: sizes[i],
        };
        at.sort_unstable_by(|&i, &j| compare_sized(&sized(i), &sized(j), self));
        let mut taken: Vec<Option<Entry>> = entries.drain(..).map(Some).collect();
        entries.extend(at.into_iter().filter_map(|i| taken[i].take()));
    }
}

/// Sorts a listing in place by one column.
pub fn sort_entries(entries: &mut [Entry], key: SortKey, descending: bool) {
    SortOrder::new(key, descending).sort(entries);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = names.iter().map(|s| (*s).to_owned()).collect();
        v.sort_by(|a, b| natural_cmp(a, b));
        v
    }

    #[test]
    fn numbers_sort_numerically() {
        assert_eq!(
            sorted(&["file10", "file2", "file1"]),
            ["file1", "file2", "file10"]
        );
        assert_eq!(
            sorted(&["v1.10", "v1.9", "v1.2"]),
            ["v1.2", "v1.9", "v1.10"]
        );
    }

    #[test]
    fn case_insensitive_and_total() {
        assert_eq!(
            sorted(&["banana", "Apple", "cherry"]),
            ["Apple", "banana", "cherry"]
        );
        assert_ne!(natural_cmp("A", "a"), Ordering::Equal);
        assert_ne!(natural_cmp("07", "7"), Ordering::Equal);
    }

    #[test]
    fn non_ascii_names() {
        assert_eq!(
            sorted(&["Zebra", "émile", "Äpfel", "apfel"]),
            ["apfel", "Zebra", "Äpfel", "émile"]
        );
        assert_eq!(natural_cmp("ÉTÉ 2", "été 10"), Ordering::Less);
        assert_eq!(sorted(&["日本10", "日本2"]), ["日本2", "日本10"]);
    }

    #[test]
    fn prefixes_and_edges() {
        assert_eq!(sorted(&["abc", "ab", "", "a"]), ["", "a", "ab", "abc"]);
        assert_eq!(sorted(&["a01b", "a1a"]), ["a1a", "a01b"]);
        assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
    }

    #[test]
    fn huge_numbers_dont_overflow() {
        let big = "x99999999999999999999999999999";
        assert_eq!(natural_cmp("x1", big), Ordering::Less);
    }

    #[test]
    fn sort_orders_save_and_read_back() {
        let order = SortOrder::new(SortKey::Modified, true);
        let json = serde_json::to_string(&order).unwrap_or_default();
        assert_eq!(json, r#"{"key":"modified","descending":true}"#);
        assert_eq!(serde_json::from_str::<SortOrder>(&json).ok(), Some(order));
        assert!(serde_json::from_str::<SortOrder>(r#"{"key":"colour"}"#).is_err());
    }

    #[test]
    fn second_columns_save_only_when_chosen() {
        let order = SortOrder {
            then: Some(ThenBy {
                key: SortKey::Size,
                descending: true,
            }),
            ..SortOrder::new(SortKey::Type, false)
        };
        let json = serde_json::to_string(&order).unwrap_or_default();
        assert_eq!(
            json,
            r#"{"key":"type","descending":false,"then":{"key":"size","descending":true}}"#
        );
        assert_eq!(serde_json::from_str::<SortOrder>(&json).ok(), Some(order));
        let plain = serde_json::from_str::<SortOrder>(r#"{"key":"size"}"#).ok();
        assert_eq!(plain, Some(SortOrder::new(SortKey::Size, false)));
    }

    #[test]
    fn second_column_breaks_ties_in_its_own_direction() {
        let mut v = vec![
            Entry::file("a.txt", 1),
            Entry::file("b.jpg", 9),
            Entry::file("c.txt", 5),
            Entry::file("d.jpg", 2),
            Entry::file("e.txt", 5),
        ];
        let order = SortOrder::new(SortKey::Type, false).clicked(SortKey::Size, true, true);
        order.sort(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        // Type A to Z; within a type, largest first; equal sizes by name in the type's direction.
        assert_eq!(names, ["b.jpg", "d.jpg", "c.txt", "e.txt", "a.txt"]);

        // Reversing the first column keeps the second one's direction; names follow the first.
        order.clicked(SortKey::Type, false, false).sort(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["e.txt", "c.txt", "a.txt", "b.jpg", "d.jpg"]);
    }

    #[test]
    fn heading_clicks() {
        let by_name = SortOrder::default();
        let newest = by_name.clicked(SortKey::Modified, true, false);
        assert_eq!(newest, SortOrder::new(SortKey::Modified, true));
        assert_eq!(
            newest.clicked(SortKey::Modified, true, false),
            SortOrder::new(SortKey::Modified, false)
        );

        // Shift adds a second column, then reverses it; the first column is untouched.
        let then_size = newest.clicked(SortKey::Size, true, true);
        assert_eq!(then_size.key, SortKey::Modified);
        assert!(then_size.descending);
        let size = |o: SortOrder| o.then.map(|t| (t.key, t.descending));
        assert_eq!(size(then_size), Some((SortKey::Size, true)));
        let reversed = then_size.clicked(SortKey::Size, true, true);
        assert_eq!(size(reversed), Some((SortKey::Size, false)));
        // Another Shift+click swaps the second column.
        let then_type = reversed.clicked(SortKey::Type, false, true);
        assert_eq!(size(then_type), Some((SortKey::Type, false)));

        // Clicking the first column (with or without Shift) reverses it and keeps the second.
        let flipped = then_size.clicked(SortKey::Modified, true, true);
        assert!(!flipped.descending);
        assert_eq!(size(flipped), Some((SortKey::Size, true)));
        assert_eq!(
            then_size.clicked(SortKey::Modified, true, false).then,
            then_size.then
        );

        // A plain click on another column (even the second one) sorts by it alone.
        assert_eq!(
            then_size.clicked(SortKey::Size, true, false),
            SortOrder::new(SortKey::Size, true)
        );
    }

    #[test]
    fn new_keys_sort_and_save() {
        use std::time::{Duration, UNIX_EPOCH};
        let at = |secs| Some(UNIX_EPOCH + Duration::from_secs(secs));
        let mut old = Entry::file("b.txt", 1);
        old.created = at(100);
        old.attributes.readonly = true;
        let mut new = Entry::file("a.zip", 1);
        new.created = at(200);
        new.attributes.archive = true;
        let mut v = vec![old.clone(), new.clone()];

        SortOrder::new(SortKey::Created, true).sort(&mut v);
        assert_eq!(v[0].name, "a.zip", "newest created first");
        SortOrder::new(SortKey::Extension, false).sort(&mut v);
        assert_eq!(v[0].name, "b.txt", "txt before zip");
        SortOrder::new(SortKey::Attributes, false).sort(&mut v);
        assert_eq!(v[0].name, "a.zip", "A before R");

        for key in SortKey::ALL {
            let json = serde_json::to_string(&SortOrder::new(key, false)).unwrap_or_default();
            assert_eq!(
                serde_json::from_str::<SortOrder>(&json).ok().map(|o| o.key),
                Some(key)
            );
        }
        assert!(SortKey::Created.starts_descending());
        assert!(!SortKey::Attributes.starts_descending());
    }

    #[test]
    fn sort_menu_choices() {
        let then_size = SortOrder::new(SortKey::Type, false).clicked(SortKey::Size, true, true);
        // The ticked key changes nothing; another starts fresh in its own direction.
        assert_eq!(then_size.chosen(SortKey::Type), then_size);
        assert_eq!(
            then_size.chosen(SortKey::Created),
            SortOrder::new(SortKey::Created, true)
        );
        assert_eq!(
            then_size.chosen(SortKey::Name),
            SortOrder::new(SortKey::Name, false)
        );
        // Turning keeps the second column as it was.
        let turned = then_size.with_descending(true);
        assert!(turned.descending);
        assert_eq!(turned.then, then_size.then);
    }

    #[test]
    fn folders_first_in_every_order() {
        let mut v = vec![
            Entry::file("a.txt", 5),
            Entry::dir("zeta"),
            Entry::file("b.txt", 1),
        ];
        sort_entries(&mut v, SortKey::Size, true);
        assert!(v[0].is_dir());
        assert_eq!(v[1].name, "a.txt");
    }

    #[test]
    fn measured_folders_sort_by_their_sizes() {
        let mut v = vec![
            Entry::dir("Small"),
            Entry::file("a.txt", 5),
            Entry::dir("big"),
            Entry::dir("unmeasured"),
            Entry::file("b.txt", 50),
        ];
        let folders: FolderBytes = [("small".to_owned(), 10), ("big".to_owned(), 900)].into();
        let largest_first = SortOrder::new(SortKey::Size, true);
        largest_first.sort_measured(&mut v, &folders);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["big", "Small", "unmeasured", "b.txt", "a.txt"]);
        // Sorted by name, measured sizes change nothing.
        SortOrder::new(SortKey::Name, false).sort_measured(&mut v, &folders);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["big", "Small", "unmeasured", "a.txt", "b.txt"]);
        // A second column by size counts too.
        let then_size = SortOrder::new(SortKey::Type, false).clicked(SortKey::Size, true, true);
        assert!(then_size.uses_size());
        then_size.sort_measured(&mut v, &folders);
        assert_eq!(v[0].name, "big");
    }

    #[test]
    fn links_to_folders_sort_with_folders() {
        let mut folder_link = Entry::file("Documents link", 0);
        folder_link.kind = crate::entry::EntryKind::Link;
        folder_link.attributes.directory = true;
        let mut file_link = Entry::file("notes link", 0);
        file_link.kind = crate::entry::EntryKind::Link;
        let mut v = vec![
            file_link,
            Entry::file("a.txt", 1),
            folder_link,
            Entry::dir("zeta"),
        ];
        sort_entries(&mut v, SortKey::Name, false);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Documents link", "zeta", "a.txt", "notes link"]);
    }
}
