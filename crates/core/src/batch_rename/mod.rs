//! Batch rename (Phase 6 task 1): the new names many items get from one set of [`Rules`], and
//! what's wrong with them, worked out as the user types. Plain logic: nothing here reads or
//! changes a file (the renames themselves go through [`crate::file_ops`]).
//!
//! The rules work on the part of a name before its ending ("photo" of "photo.JPG"; a folder's
//! whole name), in this order: find and replace, letters, number, date. The ending (".JPG") only
//! ever changes its letters. With every rule left alone, no name changes.
//!
//! - [`Rules::new_names`]: each item's new name (`None`: it keeps the one it has).
//! - [`Batch::problems`]: names Windows refuses, two items with the same name, names already
//!   taken. Names swapping places among the items (1 → 2, 2 → 1) are fine: the engine sorts that
//!   out ([`crate::file_ops`]).

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use regex::{Captures, NoExpand, Regex, RegexBuilder};

use crate::file_ops::names::{self, BadName};
use crate::file_ops::paths;

/// What happens to a name's letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Letters {
    /// As they are.
    #[default]
    Keep,
    /// all small letters
    Small,
    /// ALL CAPITALS
    Capitals,
    /// Each Word Starts With A Capital
    EachWord,
    /// Only the first letter is a capital
    FirstWord,
}

/// Where a number or date goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placing {
    /// Nowhere: none is added.
    #[default]
    Nowhere,
    /// Before the name, then a space.
    Before,
    /// After the name, following a space.
    After,
}

/// What happens to a file's ending (".JPG").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ending {
    /// As it is.
    #[default]
    Keep,
    /// .jpg
    Small,
    /// .JPG
    Capitals,
}

/// What to do to every name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The text to find (empty: nothing is replaced).
    pub find: String,
    /// What it's replaced with (empty: it's taken out).
    pub replace: String,
    /// Whether capitals and small letters must match too.
    pub match_case: bool,
    /// Whether `find` is a pattern (a regular expression); `replace` may then use `$1`, `$2`….
    pub pattern: bool,
    pub letters: Letters,
    pub number: Placing,
    /// The first item's number.
    pub start: u64,
    /// The fewest digits a number is written with (2: "01").
    pub digits: usize,
    pub date: Placing,
    pub ending: Ending,
}

impl Default for Rules {
    /// Changes nothing.
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            match_case: false,
            pattern: false,
            letters: Letters::default(),
            number: Placing::default(),
            start: 1,
            digits: 2,
            date: Placing::default(),
            ending: Ending::default(),
        }
    }
}

/// The most digits a number is padded to.
pub const MAX_DIGITS: usize = 9;

/// The pattern typed isn't a whole, valid one (perhaps it's still being typed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("that pattern has a mistake in it, or isn't finished")]
pub struct BadPattern;

/// One item to rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is now.
    pub path: PathBuf,
    /// Whether it's a folder (its whole name is its name: "v1.2" has no ending).
    pub is_folder: bool,
    /// The date a date rule writes ("2026-08-11"); empty when there's none.
    pub date: String,
}

impl Item {
    /// Its name now; `None` when Windows' name for it can't be written exactly as text (such an
    /// item is left alone).
    pub fn name(&self) -> Option<&str> {
        self.path.file_name()?.to_str()
    }
}

impl Rules {
    /// The name each item gets, in order; `None` for one that keeps its name.
    pub fn new_names(&self, items: &[Item]) -> Result<Vec<Option<String>>, BadPattern> {
        let finder = self.finder()?;
        let mut number = self.start;
        Ok(items
            .iter()
            .map(|item| {
                let old = item.name()?;
                let new = self.new_name(old, item, number, finder.as_ref());
                number = number.saturating_add(1);
                (new != old).then_some(new)
            })
            .collect())
    }

    fn finder(&self) -> Result<Option<Regex>, BadPattern> {
        if self.find.is_empty() {
            return Ok(None);
        }
        let pattern = if self.pattern {
            self.find.clone()
        } else {
            regex::escape(&self.find)
        };
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .build()
            .map(Some)
            .map_err(|e| {
                log::debug!("batch rename pattern: {e}");
                BadPattern
            })
    }

    fn new_name(&self, old: &str, item: &Item, number: u64, finder: Option<&Regex>) -> String {
        let (stem, ending) = old.split_at(names::stem_len(old, item.is_folder));
        let mut name = stem.to_owned();
        if let Some(finder) = finder {
            let replaced = if self.pattern {
                finder.replace_all(stem, |found: &Captures<'_>| fill(&self.replace, found))
            } else {
                finder.replace_all(stem, NoExpand(&self.replace))
            };
            if replaced != stem {
                // Taking a word out leaves the spaces that were around it at the ends.
                name = replaced.trim().to_owned();
            }
        }
        name = with_letters(&name, self.letters);
        let digits = self.digits.clamp(1, MAX_DIGITS);
        name = placed(name, &format!("{number:0digits$}"), self.number);
        name = placed(name, &item.date, self.date);
        name.push_str(&match self.ending {
            Ending::Keep => ending.to_owned(),
            Ending::Small => ending.to_lowercase(),
            Ending::Capitals => ending.to_uppercase(),
        });
        name
    }
}

/// `template` with `$1`, `$2`… (and `$0`, everything found) filled in; `$$` is a plain `$`. Only
/// digits belong to the number, so `$1x` is the first group and then an "x".
fn fill(template: &str, found: &Captures<'_>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('$') {
            out.push('$');
            rest = after;
            continue;
        }
        let len = rest.bytes().take_while(u8::is_ascii_digit).count();
        match rest[..len].parse::<usize>() {
            Ok(group) => out.push_str(found.get(group).map_or("", |m| m.as_str())),
            Err(_not_a_number) => out.push('$'),
        }
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

fn with_letters(name: &str, letters: Letters) -> String {
    match letters {
        Letters::Keep => name.to_owned(),
        Letters::Small => name.to_lowercase(),
        Letters::Capitals => name.to_uppercase(),
        Letters::EachWord => {
            let mut before = None;
            capitals(name, |c| {
                let starts = before
                    .replace(c)
                    .is_none_or(|b: char| !b.is_alphanumeric() && !matches!(b, '\'' | '’'));
                starts && c.is_alphanumeric()
            })
        }
        Letters::FirstWord => {
            let mut started = false;
            capitals(name, |c| {
                c.is_alphanumeric() && !std::mem::replace(&mut started, true)
            })
        }
    }
}

/// `name` in small letters, except where `capital` (asked about each letter in turn) says so.
fn capitals(name: &str, mut capital: impl FnMut(char) -> bool) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.to_lowercase().chars() {
        if capital(c) {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `extra` put before or after `name` with a space between, or alone if the name is empty.
fn placed(name: String, extra: &str, placing: Placing) -> String {
    if extra.is_empty() {
        return name;
    }
    match placing {
        Placing::Nowhere => name,
        _ if name.is_empty() => extra.to_owned(),
        Placing::Before => format!("{extra} {name}"),
        Placing::After => format!("{name} {extra}"),
    }
}

/// Why a new name can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Windows won't accept it.
    BadName(BadName),
    /// Another of the items has, or gets, the same name.
    SameTwice,
    /// Something else in the folder already has it.
    Taken,
    /// The item is inside a folder that's being renamed too: one at a time.
    FolderToo,
}

/// The names already in the items' folders, in the order of [`Batch::folders`].
#[derive(Clone, Debug, Default)]
pub struct Taken(Vec<HashSet<OsString>>);

impl Taken {
    /// Adds the next folder's names. A folder that couldn't be read is added empty: the engine
    /// checks each name again anyway, and never replaces anything.
    pub fn add_folder(&mut self, names: impl IntoIterator<Item = impl AsRef<OsStr>>) {
        self.0
            .push(names.into_iter().map(|n| paths::part(n.as_ref())).collect());
    }

    fn has(&self, folder: usize, name: &OsStr) -> bool {
        self.0.get(folder).is_some_and(|names| names.contains(name))
    }
}

/// The items of one batch rename, ready to check names for.
#[derive(Clone, Debug)]
pub struct Batch {
    items: Vec<Item>,
    /// The folders the items are in, each once.
    folders: Vec<PathBuf>,
    /// Each item's folder (an index into `folders`) and its name now, ready to compare.
    places: Vec<(usize, OsString)>,
}

impl Batch {
    /// These items, in the order they're numbered.
    pub fn new(items: Vec<Item>) -> Self {
        let mut folders: Vec<PathBuf> = Vec::new();
        let mut known: HashMap<Vec<OsString>, usize> = HashMap::new();
        let places = items
            .iter()
            .map(|item| {
                let folder = item.path.parent().unwrap_or(&item.path);
                let index = *known.entry(paths::key(folder)).or_insert_with(|| {
                    folders.push(folder.to_path_buf());
                    folders.len() - 1
                });
                let name = item.path.file_name().unwrap_or_default();
                (index, paths::part(name))
            })
            .collect();
        Self {
            items,
            folders,
            places,
        }
    }

    /// The items, in order.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The folders whose names [`Taken`] holds, in its order.
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// What's wrong with each of `names` (one per item, from [`Rules::new_names`]), if anything.
    pub fn problems(&self, names: &[Option<String>], taken: &Taken) -> Vec<Option<Problem>> {
        // Each item's new name ready to compare (its own, for one that isn't renamed).
        let after: Vec<OsString> = self
            .places
            .iter()
            .zip(names)
            .map(|((_, now), new)| {
                new.as_ref()
                    .map_or_else(|| now.clone(), |n| paths::part(OsStr::new(n)))
            })
            .collect();
        let mut wanted: HashMap<(usize, &OsStr), usize> = HashMap::new();
        // Names the items themselves give up. (A change of letter case gives nothing up.)
        let mut freed: HashSet<(usize, &OsStr)> = HashSet::new();
        for ((folder, now), after) in self.places.iter().zip(&after) {
            *wanted.entry((*folder, after.as_os_str())).or_default() += 1;
            if now != after {
                freed.insert((*folder, now.as_os_str()));
            }
        }
        let renamed_folders = self.renamed_folders(names);
        self.places
            .iter()
            .zip(names)
            .zip(&after)
            .zip(&self.items)
            .map(|((((folder, now), new), after), item)| {
                let new = new.as_ref()?;
                if let Err(bad) = names::check(new) {
                    return Some(Problem::BadName(bad));
                }
                let place = (*folder, after.as_os_str());
                if wanted.get(&place).is_some_and(|&n| n > 1) {
                    return Some(Problem::SameTwice);
                }
                if now != after && taken.has(*folder, after) && !freed.contains(&place) {
                    return Some(Problem::Taken);
                }
                paths::inside_any(&item.path, &renamed_folders).then_some(Problem::FolderToo)
            })
            .collect()
    }

    /// The folders among the items that are renamed. Empty when every item is in one folder:
    /// none can be inside another then.
    fn renamed_folders(&self, names: &[Option<String>]) -> HashSet<Vec<OsString>> {
        if self.folders.len() < 2 {
            return HashSet::new();
        }
        self.items
            .iter()
            .zip(names)
            .filter(|(item, new)| item.is_folder && new.is_some())
            .map(|(item, _)| paths::key(&item.path))
            .collect()
    }
}
