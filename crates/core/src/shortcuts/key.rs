//! Keys as they're written in the settings file ("ctrl-shift-t", "ctrl-k p"): reading them, writing
//! each in one way only, and deciding which can be a shortcut at all.
//!
//! A shortcut is one press, or Ctrl+K followed by a second key. A Shift+digit press has several
//! names, since GPUI names it by the character it types, which depends on the keyboard
//! ("ctrl-!" for Ctrl+Shift+1): here it is always "ctrl-shift-1", and [`forms`] gives the others.

/// The press that starts every two-key shortcut.
pub const LEAD: &str = "ctrl-k";

/// The characters Shift types on the digits of US and UK keyboards.
const SHIFTED_DIGITS: [(&str, &str); 12] = [
    ("!", "1"),
    ("@", "2"),
    ("\"", "2"),
    ("#", "3"),
    ("£", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
];

/// Keys that move around in a list or in text.
const MOVING: [&str; 8] = [
    "up", "down", "left", "right", "home", "end", "pageup", "pagedown",
];

/// Why a key can't be a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It types something, and typing finds items in the list.
    Types,
    /// It moves around in the list or between controls.
    Moves,
    /// Windows keeps it for itself.
    Windows,
    /// Escape always cancels.
    Escape,
    /// Ctrl+K on its own: it starts the two-key shortcuts.
    LeadAlone,
    /// The second key of a two-key shortcut is a single key, nothing held.
    SecondHeld,
    /// Not a key Shile can read (only from a settings file changed by hand).
    Unreadable,
}

/// One press: what's held, and the key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Press {
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    key: String,
}

impl Press {
    fn read(text: &str) -> Option<Self> {
        let mut press = Self::default();
        let mut rest = text;
        loop {
            // What's left when there's nothing after a "-" is the key itself ("ctrl--").
            let held = rest.split_once('-').filter(|(_, after)| !after.is_empty());
            let Some((name, after)) = held else { break };
            match name {
                "ctrl" => press.ctrl = true,
                "alt" => press.alt = true,
                "shift" => press.shift = true,
                "win" | "cmd" | "super" => press.win = true,
                _ => return None,
            }
            rest = after;
        }
        if rest.is_empty() || rest.chars().any(char::is_whitespace) {
            return None;
        }
        press.key = rest.to_lowercase();
        if (press.ctrl || press.alt) && !press.shift {
            let digit = SHIFTED_DIGITS.iter().find(|(typed, _)| *typed == press.key);
            if let Some((_, digit)) = digit {
                press.shift = true;
                press.key = (*digit).to_owned();
            }
        }
        Some(press)
    }

    fn written(&self) -> String {
        let mut text = String::new();
        for (held, name) in [
            (self.ctrl, "ctrl-"),
            (self.alt, "alt-"),
            (self.win, "win-"),
            (self.shift, "shift-"),
        ] {
            if held {
                text.push_str(name);
            }
        }
        text + &self.key
    }

    fn is_function_key(&self) -> bool {
        self.key
            .strip_prefix('f')
            .is_some_and(|n| n.parse::<u8>().is_ok())
    }

    fn refusal(&self) -> Option<Refusal> {
        let key = self.key.as_str();
        let held = self.ctrl || self.alt;
        if key == "escape" {
            Some(Refusal::Escape)
        } else if self.win || (self.alt && matches!(key, "f4" | "space" | "tab")) {
            Some(Refusal::Windows)
        } else if held || self.is_function_key() {
            (self.written() == LEAD).then_some(Refusal::LeadAlone)
        } else if key == "tab" || MOVING.contains(&key) {
            Some(Refusal::Moves)
        } else if matches!(
            key,
            "backspace" | "delete" | "insert" | "enter" | "menu" | "back" | "forward"
        ) {
            None
        } else {
            Some(Refusal::Types)
        }
    }
}

/// `key` written the one way Shile writes it, if it can be read at all. Says nothing about whether
/// it may be a shortcut ([`check`]).
pub fn canonical(key: &str) -> Option<String> {
    let presses: Vec<Press> = key
        .split_whitespace()
        .map(Press::read)
        .collect::<Option<_>>()?;
    match presses.as_slice() {
        [only] => Some(only.written()),
        [first, second] if first.written() == LEAD => {
            // Ctrl may stay held for the second key: the same shortcut.
            let second = Press {
                ctrl: false,
                ..second.clone()
            };
            Some(format!("{LEAD} {}", second.written()))
        }
        _ => None,
    }
}

/// `key` in its one written form, or why it can't be a shortcut.
pub fn check(key: &str) -> Result<String, Refusal> {
    let key = canonical(key).ok_or(Refusal::Unreadable)?;
    let refusal = match key.split_once(' ') {
        Some((_, second)) => match Press::read(second) {
            None => Some(Refusal::Unreadable),
            Some(press) if press.key == "escape" => Some(Refusal::Escape),
            Some(press) if press.alt || press.shift || press.win => Some(Refusal::SecondHeld),
            Some(_) => None,
        },
        None => Press::read(&key).map_or(Some(Refusal::Unreadable), |press| press.refusal()),
    };
    refusal.map_or(Ok(key), Err)
}

/// Every name GPUI may give `key` (a [`canonical`] one), the plain form last.
pub fn forms(key: &str) -> Vec<String> {
    let mut forms = Vec::new();
    if let Some(press) = Press::read(key)
        && press.shift
        && (press.ctrl || press.alt)
    {
        forms.extend(
            SHIFTED_DIGITS
                .iter()
                .filter(|(_, digit)| *digit == press.key)
                .map(|(typed, _)| {
                    Press {
                        shift: false,
                        key: (*typed).to_owned(),
                        ..press.clone()
                    }
                    .written()
                }),
        );
    }
    forms.push(key.to_owned());
    forms
}

/// Whether a text field has a use for `key` (a [`canonical`] one), so it must never also reach the
/// list behind the field.
pub fn edits_text(key: &str) -> bool {
    Press::read(key).is_some_and(|press| {
        !press.alt
            && (MOVING.contains(&press.key.as_str())
                || matches!(
                    press.key.as_str(),
                    "backspace" | "delete" | "insert" | "enter"
                ))
    })
}

/// What a press means while a new shortcut is being chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Escape: leave things as they were.
    Cancel,
    /// Ctrl+K: wait for the second key.
    Lead,
    /// The whole shortcut as pressed (not yet checked).
    Key(String),
}

/// What `press` means, `after_lead` when Ctrl+K came before it. Nothing for Ctrl+K again: the keys
/// repeat while they're held.
pub fn hear(press: &str, after_lead: bool) -> Option<Heard> {
    match (press, after_lead) {
        ("escape", _) => Some(Heard::Cancel),
        (LEAD, false) => Some(Heard::Lead),
        (LEAD, true) => None,
        (_, true) => Some(Heard::Key(format!("{LEAD} {press}"))),
        (_, false) => Some(Heard::Key(press.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_written_one_way_only() {
        for (from, to) in [
            ("ctrl-shift-t", "ctrl-shift-t"),
            ("shift-ctrl-T", "ctrl-shift-t"),
            ("ctrl--", "ctrl--"),
            ("ctrl-shift--", "ctrl-shift--"),
            ("ctrl-!", "ctrl-shift-1"),
            ("ctrl-&", "ctrl-shift-7"),
            ("alt-£", "alt-shift-3"),
            ("ctrl-k p", "ctrl-k p"),
            ("ctrl-k ctrl-p", "ctrl-k p"),
            ("ctrl-k -", "ctrl-k -"),
            ("F2", "f2"),
        ] {
            assert_eq!(canonical(from).as_deref(), Some(to), "{from}");
        }
        for bad in ["", "ctrl-", "hyper-x", "ctrl-j p", "ctrl-k p q"] {
            // "ctrl-" reads as a held key with nothing after it.
            assert!(
                canonical(bad).is_none() || bad == "ctrl-",
                "{bad} should not be read"
            );
            assert!(check(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn keys_with_another_job_are_refused() {
        for (key, why) in [
            ("a", Refusal::Types),
            ("shift-a", Refusal::Types),
            ("7", Refusal::Types),
            ("space", Refusal::Types),
            ("up", Refusal::Moves),
            ("shift-end", Refusal::Moves),
            ("tab", Refusal::Moves),
            ("win-e", Refusal::Windows),
            ("alt-f4", Refusal::Windows),
            ("escape", Refusal::Escape),
            ("ctrl-escape", Refusal::Escape),
            ("ctrl-k", Refusal::LeadAlone),
            ("ctrl-k escape", Refusal::Escape),
            ("ctrl-k shift-p", Refusal::SecondHeld),
        ] {
            assert_eq!(check(key), Err(why), "{key}");
        }
    }

    #[test]
    fn ordinary_shortcuts_are_allowed() {
        for key in [
            "ctrl-j",
            "ctrl-up",
            "alt-x",
            "f9",
            "shift-f9",
            "delete",
            "shift-insert",
            "backspace",
            "enter",
            "ctrl-tab",
            "ctrl-space",
            "ctrl-k 5",
            "ctrl-k space",
            "ctrl-shift-k",
        ] {
            assert_eq!(check(key).as_deref(), Ok(key));
        }
    }

    #[test]
    fn shifted_digits_have_every_keyboards_name() {
        assert_eq!(forms("ctrl-shift-2"), ["ctrl-@", "ctrl-\"", "ctrl-shift-2"]);
        assert_eq!(forms("ctrl-2"), ["ctrl-2"]);
        assert_eq!(forms("ctrl-shift-t"), ["ctrl-shift-t"]);
        assert_eq!(forms("ctrl-k 2"), ["ctrl-k 2"]);
        for form in forms("ctrl-alt-shift-2") {
            assert_eq!(canonical(&form).as_deref(), Some("ctrl-alt-shift-2"));
        }
    }

    #[test]
    fn choosing_a_shortcut_hears_one_press_or_ctrl_k_and_another() {
        let key = |text: &str| Some(Heard::Key(text.to_owned()));
        assert_eq!(hear("ctrl-j", false), key("ctrl-j"));
        assert_eq!(hear("ctrl-k", false), Some(Heard::Lead));
        assert_eq!(hear("ctrl-k", true), None);
        assert_eq!(hear("k", true), key("ctrl-k k"));
        assert_eq!(hear("ctrl-p", true), key("ctrl-k ctrl-p"));
        assert_eq!(hear("escape", false), Some(Heard::Cancel));
        assert_eq!(hear("escape", true), Some(Heard::Cancel));
    }

    #[test]
    fn keys_a_text_field_uses_are_known() {
        for key in ["backspace", "ctrl-backspace", "shift-insert", "ctrl-left"] {
            assert!(edits_text(key), "{key}");
        }
        for key in ["f2", "ctrl-t", "alt-up", "ctrl-k delete"] {
            assert!(!edits_text(key), "{key}");
        }
    }
}
