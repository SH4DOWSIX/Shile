//! The name index's names (Phase 5 task 5a): each distinct name kept **once**, all of them in one
//! string, so a million `desktop.ini`s and `index.js`s cost one copy each. A name is known by its
//! number ([`NameId`]); [`NameTable::get`] gives it back.
//!
//! [`NameTableBuilder`] collects names while a drive is read, giving a name seen before its old
//! number. The finished table is just the string and where each name starts in it, which is also
//! how it's saved ([`super::store`]).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

/// A name's number in its [`NameTable`].
pub type NameId = u32;

/// Every distinct name, in one string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameTable {
    /// All the names, one after another.
    text: String,
    /// Where each name starts in `text`, plus one more entry for the end: name `i` is
    /// `text[starts[i]..starts[i + 1]]`. Never empty (the first entry is 0).
    starts: Vec<u32>,
}

impl Default for NameTable {
    fn default() -> Self {
        Self {
            text: String::new(),
            starts: vec![0],
        }
    }
}

impl NameTable {
    /// How many distinct names there are.
    pub fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Name number `id`. An unknown number gives an empty name (never a panic).
    pub fn get(&self, id: NameId) -> &str {
        let id = id as usize;
        match (self.starts.get(id), self.starts.get(id + 1)) {
            (Some(&start), Some(&end)) => self.text.get(start as usize..end as usize).unwrap_or(""),
            _ => "",
        }
    }

    /// All the names, one after another (for saving).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where each name starts, plus the end (for saving).
    pub fn starts(&self) -> &[u32] {
        &self.starts
    }

    /// The memory the table uses, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.text.capacity() + self.starts.capacity() * size_of::<u32>()
    }

    /// A table from saved parts, checked so a damaged file can't give wrong slices: `starts`
    /// begins at 0, never goes backwards, ends at the text's end, and every start falls between
    /// two characters.
    pub fn from_parts(text: String, starts: Vec<u32>) -> Result<Self, &'static str> {
        if starts.first() != Some(&0) {
            return Err("the names don't start at the beginning");
        }
        if starts.last().map(|&end| end as usize) != Some(text.len()) {
            return Err("the names don't end at the end of the text");
        }
        if starts.windows(2).any(|pair| pair[0] > pair[1]) {
            return Err("the names are out of order");
        }
        if starts.iter().any(|&s| !text.is_char_boundary(s as usize)) {
            return Err("a name starts inside a character");
        }
        Ok(Self { text, starts })
    }
}

/// Collects names, keeping each distinct one once.
#[derive(Debug, Default)]
pub struct NameTableBuilder {
    table: NameTable,
    /// A name's hash → the first name seen with that hash.
    by_hash: HashMap<u64, NameId>,
    /// Names whose hash was already taken by a different name (very rare).
    clashes: HashMap<Box<str>, NameId>,
}

/// Why a name (or an item) couldn't be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TooMany {
    /// The names together passed what one table can hold (4 GB of text).
    #[error("too many names to keep in one list")]
    Names,
    /// The items passed what one index can number (over 4 billion).
    #[error("too many items to keep in one list")]
    Items,
}

impl NameTableBuilder {
    /// The number for `name`: its old number if it was seen before, a new one otherwise.
    pub fn intern(&mut self, name: &str) -> Result<NameId, TooMany> {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let hash = hasher.finish();
        match self.by_hash.get(&hash) {
            Some(&id) if self.table.get(id) == name => Ok(id),
            Some(_) => {
                if let Some(&id) = self.clashes.get(name) {
                    return Ok(id);
                }
                let id = self.push(name)?;
                self.clashes.insert(name.into(), id);
                Ok(id)
            }
            None => {
                let id = self.push(name)?;
                self.by_hash.insert(hash, id);
                Ok(id)
            }
        }
    }

    fn push(&mut self, name: &str) -> Result<NameId, TooMany> {
        let id = NameId::try_from(self.table.len()).map_err(|_too_many| TooMany::Names)?;
        let end =
            u32::try_from(self.table.text.len() + name.len()).map_err(|_too_big| TooMany::Names)?;
        self.table.text.push_str(name);
        self.table.starts.push(end);
        Ok(id)
    }

    /// The finished table, trimmed to size.
    pub fn finish(self) -> NameTable {
        let mut table = self.table;
        table.text.shrink_to_fit();
        table.starts.shrink_to_fit();
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_each_name_once() {
        let mut names = NameTableBuilder::default();
        let a = names.intern("desktop.ini");
        let b = names.intern("notes.txt");
        let c = names.intern("desktop.ini");
        assert_eq!(a, c);
        assert_ne!(a, b);
        let table = names.finish();
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(a.unwrap_or(9)), "desktop.ini");
        assert_eq!(table.get(b.unwrap_or(9)), "notes.txt");
        assert_eq!(table.text(), "desktop.ininotes.txt");
    }

    #[test]
    fn names_differing_only_in_case_are_kept_apart() {
        let mut names = NameTableBuilder::default();
        assert_ne!(names.intern("Read Me"), names.intern("read me"));
    }

    #[test]
    fn an_unknown_number_gives_an_empty_name() {
        let mut names = NameTableBuilder::default();
        assert_eq!(names.intern("a"), Ok(0));
        assert_eq!(names.finish().get(7), "");
        assert_eq!(NameTable::default().get(0), "");
    }

    #[test]
    fn accented_and_empty_names_round_trip() {
        let mut names = NameTableBuilder::default();
        let ids: Vec<_> = ["Café", "", "日本語.txt"]
            .iter()
            .map(|n| names.intern(n).unwrap_or(99))
            .collect();
        let table = names.finish();
        let back: Vec<_> = ids.iter().map(|&id| table.get(id)).collect();
        assert_eq!(back, ["Café", "", "日本語.txt"]);
    }

    #[test]
    fn saved_parts_are_checked() {
        let ok = NameTable::from_parts("abcd".into(), vec![0, 1, 4]);
        assert_eq!(ok.map(|t| t.get(1).to_owned()), Ok("bcd".to_owned()));
        assert!(NameTable::from_parts("abcd".into(), vec![1, 4]).is_err());
        assert!(NameTable::from_parts("abcd".into(), vec![0, 3]).is_err());
        assert!(NameTable::from_parts("abcd".into(), vec![0, 3, 2, 4]).is_err());
        assert!(NameTable::from_parts("é".into(), vec![0, 1, 2]).is_err());
        assert!(NameTable::from_parts(String::new(), vec![]).is_err());
    }
}
