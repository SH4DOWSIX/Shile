//! The user's own keyboard shortcuts (Phase 6 task 8): what was changed, kept in the settings, and
//! which keys every command has as a result. Keys themselves are in [`key`].
//!
//! Only commands that were changed are kept ([`CustomKeys`]), so the others follow Shile's own
//! keys, also when a later version changes them. Two rules hold whatever the file says:
//! - A key runs one command. A key the user gave to a command is taken from the one that had it.
//! - Commands marked `fixed` always keep their keys (Ctrl+Z always undoes).

pub mod key;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Deserializer, Serialize};

/// A command that has a shortcut or could have one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Its name in the settings file. Never changes.
    pub id: String,
    /// Its own keys ([`key::canonical`]), the familiar one first.
    pub defaults: Vec<String>,
    /// Its keys can't be changed, nor taken by another command.
    pub fixed: bool,
}

/// The commands whose keys the user changed, each with all the keys it has now (perhaps none).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CustomKeys(BTreeMap<String, Vec<String>>);

/// Reads what it can: an entry that isn't a list of keys is dropped on its own.
impl<'de> Deserialize<'de> for CustomKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let entries = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
        let read = entries
            .into_iter()
            .filter_map(|(id, keys)| match Vec::deserialize(keys) {
                Ok(keys) => Some((id, keys)),
                Err(e) => {
                    log::warn!("the shortcut of {id} was unusable and was reset: {e}");
                    None
                }
            });
        Ok(Self(read.collect()))
    }
}

impl CustomKeys {
    /// The keys each of `commands` has, in their order, the familiar one first.
    pub fn resolve(&self, commands: &[Command]) -> Vec<Vec<String>> {
        // Who has which key: fixed commands first, then the user's choices, then Shile's own.
        let mut holder: HashMap<String, usize> = HashMap::new();
        for (i, command) in commands.iter().enumerate().filter(|(_, c)| c.fixed) {
            for key in &command.defaults {
                holder.insert(key.clone(), i);
            }
        }
        let wanted: Vec<Option<Vec<String>>> = commands
            .iter()
            .map(|command| self.wanted(command))
            .collect();
        for (i, keys) in wanted.iter().enumerate() {
            for key in keys.iter().flatten() {
                holder.entry(key.clone()).or_insert(i);
            }
        }
        commands
            .iter()
            .zip(wanted)
            .enumerate()
            .map(|(i, (command, wanted))| {
                let mut keys: Vec<String> = Vec::new();
                for key in wanted.unwrap_or_else(|| command.defaults.clone()) {
                    if *holder.entry(key.clone()).or_insert(i) == i && !keys.contains(&key) {
                        keys.push(key);
                    }
                }
                keys
            })
            .collect()
    }

    /// The usable keys the user gave `command`, if they changed it.
    fn wanted(&self, command: &Command) -> Option<Vec<String>> {
        if command.fixed {
            return None;
        }
        let keys = self.0.get(&command.id)?;
        Some(
            keys.iter()
                .filter_map(|key| match allowed(command, key) {
                    Ok(key) => Some(key),
                    Err(why) => {
                        log::warn!("{key:?} can't be a shortcut of {}: {why:?}", command.id);
                        None
                    }
                })
                .collect(),
        )
    }

    /// Gives the command at `index` of `commands` the key `key`, in place of `replacing` or beside
    /// its others. Whoever had it loses it. Nothing happens for a key that isn't [`allowed`], or
    /// when either command's keys are fixed.
    pub fn give(&mut self, commands: &[Command], index: usize, replacing: Option<&str>, key: &str) {
        let Some(command) = commands.get(index).filter(|c| !c.fixed) else {
            return;
        };
        let Ok(key) = allowed(command, key) else {
            return;
        };
        let now = self.resolve(commands);
        let had = now.iter().position(|keys| keys.contains(&key));
        if had.is_some_and(|had| commands[had].fixed) {
            return;
        }
        let mut keys = now[index].clone();
        let at = replacing.and_then(|old| keys.iter().position(|k| k == old));
        match at {
            _ if replacing == Some(key.as_str()) => return,
            Some(at) => keys[at] = key.clone(),
            None => keys.push(key.clone()),
        }
        // Once each: the key may have been another of its own.
        let mut seen = Vec::new();
        keys.retain(|k| {
            !seen.contains(k) && {
                seen.push(k.clone());
                true
            }
        });
        self.take_from_others(commands, index, std::slice::from_ref(&key));
        self.keep(command, keys);
    }

    /// Takes `key` from the command at `index`.
    pub fn take_away(&mut self, commands: &[Command], index: usize, key: &str) {
        let Some(command) = commands.get(index).filter(|c| !c.fixed) else {
            return;
        };
        let mut keys = self.resolve(commands).swap_remove(index);
        keys.retain(|k| k != key);
        self.keep(command, keys);
    }

    /// Puts the command at `index` back to its own keys, taking them from whoever has them now.
    pub fn reset(&mut self, commands: &[Command], index: usize) {
        let Some(command) = commands.get(index) else {
            return;
        };
        self.0.remove(&command.id);
        self.take_from_others(commands, index, &command.defaults);
    }

    /// Takes `keys` out of the choices made for other commands. One left with nothing goes back to
    /// its own keys.
    fn take_from_others(&mut self, commands: &[Command], index: usize, keys: &[String]) {
        for (_, other) in commands.iter().enumerate().filter(|(i, _)| *i != index) {
            let Some(theirs) = self.0.get_mut(&other.id) else {
                continue;
            };
            let before = theirs.len();
            theirs.retain(|k| key::canonical(k).is_none_or(|k| !keys.contains(&k)));
            let lost = theirs.len() < before;
            if lost && (theirs.is_empty() || *theirs == other.defaults) {
                self.0.remove(&other.id);
            }
        }
    }

    fn keep(&mut self, command: &Command, keys: Vec<String>) {
        if keys == command.defaults {
            self.0.remove(&command.id);
        } else {
            self.0.insert(command.id.clone(), keys);
        }
    }
}

/// `key` as it's kept, or why `command` can't have it. Its own keys are always fine (Space for
/// Quick Look).
pub fn allowed(command: &Command, key: &str) -> Result<String, key::Refusal> {
    match key::canonical(key) {
        Some(key) if command.defaults.contains(&key) => Ok(key),
        _ => key::check(key),
    }
}

#[cfg(test)]
mod tests;
