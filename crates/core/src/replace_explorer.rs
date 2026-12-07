//! Opening folders with Shile instead of File Explorer (Phase 7 task 2): which of Windows'
//! settings (registry values) that takes, and putting every one of them back (S6).
//!
//! Windows looks up what opens a folder, a drive and Win+E under the user's own
//! `Software\Classes`. [`turn_on`] first writes down what was there (a [`Record`], one value
//! written in one step), then sets [`entries`]. [`turn_off`] goes by the record: each value that is
//! still Shile's gets back what it was, one that another program changed since is left alone, and
//! keys made for it go if nothing else is in them. Stopped anywhere in between, the record is
//! still there and turning off still works.
//!
//! Everything goes through [`Registry`], so the tests use a pretend one. The real one is
//! `platform::registry`; `app::replace_explorer` is the setting.

use serde::{Deserialize, Serialize};

use crate::launch::FROM_WINDOWS;

/// Where every changed setting is: the user's own, never the whole PC's.
const CLASSES: &str = r"Software\Classes";
/// What was there before, while Shile opens folders.
const RECORD_KEY: &str = r"Software\Shile";
const RECORD_NAME: &str = "OpensFolders";
/// The kind of value that is text (`REG_SZ`).
const TEXT: u32 = 1;

/// A registry value: its kind and its bytes, exactly as Windows keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Value {
    pub kind: u32,
    pub data: Vec<u8>,
}

impl Value {
    /// A text value.
    pub fn text(text: &str) -> Self {
        let units = text.encode_utf16().chain([0]);
        Self {
            kind: TEXT,
            data: units.flat_map(u16::to_le_bytes).collect(),
        }
    }

    fn as_text(&self) -> Option<String> {
        if self.kind != TEXT {
            return None;
        }
        let units: Vec<u16> = self
            .data
            .as_chunks()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .take_while(|&unit| unit != 0)
            .collect();
        String::from_utf16(&units).ok()
    }
}

/// The current user's registry. Keys are paths below `HKEY_CURRENT_USER`; an empty `name` is a
/// key's own ("default") value. Errors are in Windows' words.
pub trait Registry {
    /// The value, or `None` if it (or its key) isn't there.
    fn read(&self, key: &str, name: &str) -> Result<Option<Value>, String>;
    /// Sets the value, making its key if needed.
    fn write(&self, key: &str, name: &str, value: &Value) -> Result<(), String>;
    /// Removes the value. One that isn't there is fine.
    fn remove(&self, key: &str, name: &str) -> Result<(), String>;
    /// Whether the key is there.
    fn has_key(&self, key: &str) -> Result<bool, String>;
    /// Removes the key if nothing at all is in it. One that isn't there is fine.
    fn remove_empty_key(&self, key: &str) -> Result<(), String>;
}

/// One value Shile sets.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    key: String,
    name: &'static str,
    value: Value,
}

/// What makes `program` open folders, drives and Win+E.
fn entries(program: &str) -> Vec<Entry> {
    let entry = |key: &str, name, text: &str| Entry {
        key: format!(r"{CLASSES}\{key}"),
        name,
        value: Value::text(text),
    };
    let opens = format!("\"{program}\" {FROM_WINDOWS} \"%1\"");
    // Win+E: Windows' "new Explorer window". Its own way of opening one (`DelegateExecute`) comes
    // before the command unless the user's own is empty.
    let win_e = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command";
    vec![
        // The command before what makes it the default, so there's always one to run.
        entry(r"Directory\shell\open\command", "", &opens),
        entry(r"Directory\shell", "", "open"),
        entry(r"Drive\shell\open\command", "", &opens),
        entry(r"Drive\shell", "", "open"),
        entry(win_e, "", &format!("\"{program}\"")),
        entry(win_e, "DelegateExecute", ""),
    ]
}

/// What Shile changed, kept while it opens folders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    /// The Shile that folders open with.
    program: String,
    /// The data folder of the Shile whose setting this is: one tried out with another folder
    /// leaves it alone.
    owner: String,
    changes: Vec<Change>,
    /// Keys that weren't there, outer ones first.
    made_keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Change {
    key: String,
    name: String,
    before: Option<Value>,
    ours: Value,
}

/// Makes folders open with `program`, for the Shile whose data folder is `owner`. If anything
/// can't be set, everything is put back.
pub fn turn_on(registry: &dyn Registry, program: &str, owner: &str) -> Result<(), String> {
    // Already on (or left half done): back to how it was first, so the record is never of
    // Shile's own values.
    if let Some(record) = read_record(registry)? {
        undo(registry, &record)?;
    }
    let mut record = Record {
        program: program.to_owned(),
        owner: owner.to_owned(),
        changes: Vec::new(),
        made_keys: Vec::new(),
    };
    for entry in entries(program) {
        for key in with_parents(&entry.key) {
            if !record.made_keys.contains(&key) && !registry.has_key(&key)? {
                record.made_keys.push(key);
            }
        }
        record.changes.push(Change {
            before: registry.read(&entry.key, entry.name)?,
            key: entry.key,
            name: entry.name.to_owned(),
            ours: entry.value,
        });
    }
    let text = serde_json::to_string(&record).map_err(|e| e.to_string())?;
    registry.write(RECORD_KEY, RECORD_NAME, &Value::text(&text))?;
    for change in &record.changes {
        if let Err(why) = registry.write(&change.key, &change.name, &change.ours) {
            return match undo(registry, &record) {
                Ok(()) => Err(why),
                Err(then) => Err(format!("{why}; putting it back: {then}")),
            };
        }
    }
    Ok(())
}

/// Puts everything back, if it was the Shile with the data folder `owner` that changed it.
pub fn turn_off(registry: &dyn Registry, owner: &str) -> Result<(), String> {
    match read_record(registry)? {
        Some(record) if same_owner(&record, owner) => undo(registry, &record),
        Some(_) => Ok(()),
        // All put back; only the record's own key can be left, if it was stopped at the very end.
        None => registry.remove_empty_key(RECORD_KEY),
    }
}

/// Puts everything back if it's `program` that folders open with, whichever data folder turned it
/// on: that program is about to be removed. Answers whether it was.
pub fn turn_off_for(registry: &dyn Registry, program: &str) -> Result<bool, String> {
    match read_record(registry)? {
        Some(record) if record.program.to_lowercase() == program.to_lowercase() => {
            undo(registry, &record).map(|()| true)
        }
        Some(_) => Ok(false),
        None => registry.remove_empty_key(RECORD_KEY).map(|()| false),
    }
}

/// Run at start-up: makes Windows and the setting (`wanted`) agree, and answers whether folders
/// open with Shile. Another program that took over since is left to it. If Shile was moved
/// (`exists` says whether its old program is still there), folders follow to `program`. A portable
/// Shile's data folder moves with it, so then that may be another one too.
pub fn settle(
    registry: &dyn Registry,
    wanted: bool,
    program: &str,
    owner: &str,
    exists: &dyn Fn(&str) -> bool,
) -> Result<bool, String> {
    let Some(record) = read_record(registry)? else {
        return Ok(false);
    };
    if !same_owner(&record, owner) && (!wanted || exists(&record.program)) {
        return Ok(false);
    }
    if !wanted || !is_intact(registry, &record)? {
        undo(registry, &record)?;
        return Ok(false);
    }
    if !exists(&record.program) {
        turn_on(registry, program, owner)?;
    }
    Ok(true)
}

fn same_owner(record: &Record, owner: &str) -> bool {
    record.owner.to_lowercase() == owner.to_lowercase()
}

/// Whether every value is still as Shile set it.
fn is_intact(registry: &dyn Registry, record: &Record) -> Result<bool, String> {
    for change in &record.changes {
        if registry.read(&change.key, &change.name)?.as_ref() != Some(&change.ours) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Puts back what `record` says, then forgets it. If something can't be put back, the rest still
/// is, and the record stays for another try.
fn undo(registry: &dyn Registry, record: &Record) -> Result<(), String> {
    let mut problem = None;
    let mut note = |result: Result<(), String>| {
        if let Err(why) = result {
            problem.get_or_insert(why);
        }
    };
    // The other way round: the default goes before the command it points to.
    for change in record.changes.iter().rev() {
        note(put_back(registry, change));
    }
    for key in record.made_keys.iter().rev() {
        if is_in_classes(key) {
            note(registry.remove_empty_key(key));
        }
    }
    if let Some(why) = problem {
        return Err(why);
    }
    registry.remove(RECORD_KEY, RECORD_NAME)?;
    registry.remove_empty_key(RECORD_KEY)
}

fn put_back(registry: &dyn Registry, change: &Change) -> Result<(), String> {
    // Not set yet, or another program's by now: not Shile's to touch.
    if !is_in_classes(&change.key)
        || registry.read(&change.key, &change.name)?.as_ref() != Some(&change.ours)
    {
        return Ok(());
    }
    match &change.before {
        Some(before) => registry.write(&change.key, &change.name, before),
        None => registry.remove(&change.key, &change.name),
    }
}

/// Nothing outside the user's classes is ever put back or removed, whatever the record says.
fn is_in_classes(key: &str) -> bool {
    key.strip_prefix(CLASSES)
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('\\'))
}

fn read_record(registry: &dyn Registry) -> Result<Option<Record>, String> {
    let Some(value) = registry.read(RECORD_KEY, RECORD_NAME)? else {
        return Ok(None);
    };
    value
        .as_text()
        .and_then(|text| serde_json::from_str(&text).ok())
        .map(Some)
        .ok_or_else(|| "the note of what was there before can't be read".to_owned())
}

/// `key` and the keys it's in, below [`CLASSES`], outer ones first.
fn with_parents(key: &str) -> Vec<String> {
    key.match_indices('\\')
        .map(|(at, _)| &key[..at])
        .chain([key])
        .filter(|key| is_in_classes(key))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
#[path = "replace_explorer_tests.rs"]
mod tests;
