//! Tests of [`super`] on a pretend registry.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use super::*;

const SHILE: &str = r"D:\Apps\Shile\shile.exe";
const OWNER: &str = r"C:\Users\me\AppData\Roaming\Shile";
const FOLDER: &str = r"Software\Classes\Directory\shell";
const COMMAND: &str = r"Software\Classes\Directory\shell\open\command";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct State {
    keys: BTreeSet<String>,
    values: BTreeMap<(String, String), Value>,
}

/// A registry in memory, which can refuse after some number of changes.
#[derive(Default)]
struct Fake {
    state: RefCell<State>,
    /// Changes still allowed; `None`: any number.
    allowed: Cell<Option<usize>>,
}

impl Fake {
    /// What a PC in use has: the user's own entries beside the ones Shile needs.
    fn used() -> Self {
        let fake = Self::default();
        fake.put(FOLDER, "", "open");
        fake.put(&format!(r"{FOLDER}\VSCode\command"), "", "code \"%V\"");
        fake.state.borrow_mut().values.insert(
            (r"Software\Classes\Drive\shell".into(), String::new()),
            // Text with variables in it (REG_EXPAND_SZ), not plain text.
            Value {
                kind: 2,
                data: vec![110, 0, 0, 0],
            },
        );
        fake.add_keys(r"Software\Classes\Drive\shell");
        fake
    }

    fn put(&self, key: &str, name: &str, text: &str) {
        self.write(key, name, &Value::text(text)).expect("written");
    }

    fn text(&self, key: &str) -> Option<String> {
        self.read(key, "").expect("read")?.as_text()
    }

    fn add_keys(&self, key: &str) {
        let mut state = self.state.borrow_mut();
        for (at, _) in key.match_indices('\\') {
            state.keys.insert(key[..at].to_owned());
        }
        state.keys.insert(key.to_owned());
    }

    fn change(&self) -> Result<(), String> {
        match self.allowed.get() {
            Some(0) => Err("refused".into()),
            Some(left) => {
                self.allowed.set(Some(left - 1));
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn snapshot(&self) -> State {
        self.state.borrow().clone()
    }
}

impl Registry for Fake {
    fn read(&self, key: &str, name: &str) -> Result<Option<Value>, String> {
        let at = (key.to_owned(), name.to_owned());
        Ok(self.state.borrow().values.get(&at).cloned())
    }

    fn write(&self, key: &str, name: &str, value: &Value) -> Result<(), String> {
        self.change()?;
        self.add_keys(key);
        let at = (key.to_owned(), name.to_owned());
        self.state.borrow_mut().values.insert(at, value.clone());
        Ok(())
    }

    fn remove(&self, key: &str, name: &str) -> Result<(), String> {
        self.change()?;
        let at = (key.to_owned(), name.to_owned());
        self.state.borrow_mut().values.remove(&at);
        Ok(())
    }

    fn has_key(&self, key: &str) -> Result<bool, String> {
        Ok(self.state.borrow().keys.contains(key))
    }

    fn remove_empty_key(&self, key: &str) -> Result<(), String> {
        self.change()?;
        let mut state = self.state.borrow_mut();
        let inside = format!("{key}\\");
        let in_use = state.keys.iter().any(|k| k.starts_with(&inside))
            || state.values.keys().any(|(k, _)| k == key);
        if !in_use {
            state.keys.remove(key);
        }
        Ok(())
    }
}

fn there(_: &str) -> bool {
    true
}

#[test]
fn on_opens_folders_drives_and_win_e_with_shile() {
    let fake = Fake::used();
    turn_on(&fake, SHILE, OWNER).expect("on");
    let opens = format!("\"{SHILE}\" --from-windows \"%1\"");
    assert_eq!(fake.text(COMMAND), Some(opens.clone()));
    assert_eq!(fake.text(FOLDER).as_deref(), Some("open"));
    let drive = r"Software\Classes\Drive\shell";
    assert_eq!(fake.text(drive).as_deref(), Some("open"));
    assert_eq!(fake.text(&format!(r"{drive}\open\command")), Some(opens));
}

#[test]
fn off_leaves_everything_as_it_was() {
    for fake in [Fake::default(), Fake::used()] {
        // The outermost keys are always there on a real PC.
        fake.add_keys(CLASSES);
        let before = fake.snapshot();
        turn_on(&fake, SHILE, OWNER).expect("on");
        assert_ne!(fake.snapshot(), before);
        // Twice in a row, and from another place: still the first state that comes back.
        turn_on(&fake, r"E:\Shile.exe", OWNER).expect("on again");
        turn_off(&fake, OWNER).expect("off");
        assert_eq!(fake.snapshot(), before);
        turn_off(&fake, OWNER).expect("off twice is fine");
        assert_eq!(fake.snapshot(), before);
    }
}

#[test]
fn stopped_anywhere_it_can_still_be_put_back() {
    let fake = Fake::used();
    let before = fake.snapshot();
    for allowed in 0..60 {
        fake.allowed.set(Some(allowed));
        let on = turn_on(&fake, SHILE, OWNER);
        let off = on.as_ref().map_or(Ok(()), |()| turn_off(&fake, OWNER));
        fake.allowed.set(None);
        turn_off(&fake, OWNER).expect("off");
        assert_eq!(fake.snapshot(), before, "stopped after {allowed}");
        if allowed == 59 {
            assert!(on.is_ok() && off.is_ok(), "60 changes are enough");
        }
    }
}

#[test]
fn what_another_program_changed_since_is_left_alone() {
    let fake = Fake::used();
    turn_on(&fake, SHILE, OWNER).expect("on");
    fake.put(FOLDER, "", "openinother");
    fake.put(&format!(r"{FOLDER}\openinother\command"), "", "other.exe");
    // At the next start Shile sees that it lost the folders, and takes its own things away.
    assert_eq!(settle(&fake, true, SHILE, OWNER, &there), Ok(false));
    assert_eq!(fake.text(FOLDER).as_deref(), Some("openinother"));
    assert_eq!(fake.text(COMMAND), None);
    assert_eq!(read_record(&fake), Ok(None));
}

#[test]
fn a_key_someone_else_put_something_in_stays() {
    let fake = Fake::used();
    turn_on(&fake, SHILE, OWNER).expect("on");
    let theirs = format!(r"{FOLDER}\open");
    fake.put(&theirs, "Icon", "other.ico");
    turn_off(&fake, OWNER).expect("off");
    assert!(fake.read(&theirs, "Icon").expect("read").is_some());
    assert_eq!(fake.has_key(COMMAND), Ok(false));
}

#[test]
fn start_up_follows_the_setting() {
    let fake = Fake::used();
    let before = fake.snapshot();
    // On in the settings file, but not in Windows: never turned on by itself.
    assert_eq!(settle(&fake, true, SHILE, OWNER, &there), Ok(false));
    assert_eq!(fake.snapshot(), before);

    turn_on(&fake, SHILE, OWNER).expect("on");
    let on = fake.snapshot();
    assert_eq!(settle(&fake, true, SHILE, OWNER, &there), Ok(true));
    // Another copy of Shile while the first is still there changes nothing.
    assert_eq!(settle(&fake, true, r"E:\s.exe", OWNER, &there), Ok(true));
    assert_eq!(fake.snapshot(), on);
    // Moved: the folders follow.
    assert_eq!(
        settle(&fake, true, r"E:\s.exe", OWNER, &|_| false),
        Ok(true)
    );
    assert_eq!(
        fake.text(COMMAND).as_deref(),
        Some("\"E:\\s.exe\" --from-windows \"%1\"")
    );
    // Off in the settings file (stopped while turning it off): finished now.
    assert_eq!(settle(&fake, false, SHILE, OWNER, &there), Ok(false));
    assert_eq!(fake.snapshot(), before);
}

#[test]
fn a_shile_with_another_data_folder_leaves_it_alone() {
    let fake = Fake::used();
    turn_on(&fake, SHILE, OWNER).expect("on");
    let on = fake.snapshot();
    for wanted in [false, true] {
        assert_eq!(
            settle(&fake, wanted, SHILE, r"D:\try\Shile", &there),
            Ok(false)
        );
    }
    turn_off(&fake, r"D:\try\Shile").expect("off");
    assert_eq!(fake.snapshot(), on);
}

#[test]
fn folders_follow_a_portable_shile_that_moved() {
    let (old, new) = (r"E:\Shile\Shile data", r"F:\Tools\Shile data");
    let program = r"F:\Tools\shile.exe";
    let fake = Fake::used();
    let before = fake.snapshot();
    turn_on(&fake, r"E:\Shile\shile.exe", old).expect("on");
    let on = fake.snapshot();
    // One that isn't meant to open folders doesn't take them over.
    assert_eq!(settle(&fake, false, program, new, &|_| false), Ok(false));
    assert_eq!(fake.snapshot(), on);

    assert_eq!(settle(&fake, true, program, new, &|_| false), Ok(true));
    let opens = format!("\"{program}\" --from-windows \"%1\"");
    assert_eq!(fake.text(COMMAND), Some(opens));
    turn_off(&fake, new).expect("off");
    assert_eq!(fake.snapshot(), before);
}

#[test]
fn uninstalling_puts_back_only_what_opens_with_that_shile() {
    let fake = Fake::used();
    let before = fake.snapshot();
    assert_eq!(turn_off_for(&fake, SHILE), Ok(false));
    assert_eq!(fake.snapshot(), before);

    turn_on(&fake, SHILE, OWNER).expect("on");
    let on = fake.snapshot();
    assert_eq!(turn_off_for(&fake, r"E:\Other\shile.exe"), Ok(false));
    assert_eq!(fake.snapshot(), on);
    assert_eq!(turn_off_for(&fake, &SHILE.to_uppercase()), Ok(true));
    assert_eq!(fake.snapshot(), before);

    // Refused part-way: said so, and it works the next time.
    turn_on(&fake, SHILE, OWNER).expect("on");
    fake.allowed.set(Some(3));
    assert!(turn_off_for(&fake, SHILE).is_err());
    fake.allowed.set(None);
    assert_eq!(turn_off_for(&fake, SHILE), Ok(true));
    assert_eq!(fake.snapshot(), before);

    fake.put(RECORD_KEY, RECORD_NAME, "{oops");
    assert!(turn_off_for(&fake, SHILE).is_err());
}

#[test]
fn a_damaged_record_is_never_guessed_at() {
    let fake = Fake::used();
    fake.put(RECORD_KEY, RECORD_NAME, "{oops");
    let before = fake.snapshot();
    assert!(turn_on(&fake, SHILE, OWNER).is_err());
    assert!(turn_off(&fake, OWNER).is_err());
    assert_eq!(fake.snapshot(), before);
}

#[test]
fn only_the_users_classes_are_put_back() {
    assert!(is_in_classes(COMMAND));
    for key in [
        CLASSES,
        r"Software\Classes\",
        r"Software\ClassesX\a",
        "Software",
    ] {
        assert!(!is_in_classes(key), "{key}");
    }
    assert_eq!(
        with_parents(r"Software\Classes\Drive\shell"),
        [r"Software\Classes\Drive", r"Software\Classes\Drive\shell"]
    );
}
