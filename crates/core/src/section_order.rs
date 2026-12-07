//! The order of a page's sections and which are hidden: shared by the sidebar
//! ([`crate::sidebar_layout`]) and the Home page ([`crate::home_layout`]).
//!
//! Every section always has a place in the order, hidden or not, so a section that comes back
//! returns where it was. Reading a stored order is forgiving: unknown names and repeats are
//! dropped, and a section missing from it (say, one added by a newer Shile) goes back to its usual
//! place.

use std::fmt::Debug;

use serde::{Deserialize, Deserializer, Serialize};

use crate::lenient::lenient_list;

/// A kind of section: the full list, in its usual order.
pub trait SectionKind: Copy + Eq + Debug + 'static {
    /// Every section, in the usual order.
    const ALL: &'static [Self];
}

/// Which way to move a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Towards the top.
    Up,
    /// Towards the bottom.
    Down,
}

/// The sections in their order, and which are hidden. Stored as
/// `{"order":[...],"hidden":[...]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SectionOrder<S> {
    /// Every section, top to bottom (hidden ones keep their place for when they come back).
    order: Vec<S>,
    /// Sections not shown.
    hidden: Vec<S>,
}

impl<S: SectionKind> Default for SectionOrder<S> {
    fn default() -> Self {
        Self {
            order: S::ALL.to_vec(),
            hidden: Vec::new(),
        }
    }
}

/// The order as stored, before it's tidied up.
#[derive(Deserialize)]
#[serde(default, bound(deserialize = "S: Deserialize<'de>"))]
struct Stored<S> {
    #[serde(deserialize_with = "lenient_list")]
    order: Vec<S>,
    #[serde(deserialize_with = "lenient_list")]
    hidden: Vec<S>,
}

impl<S> Default for Stored<S> {
    fn default() -> Self {
        Self {
            order: Vec::new(),
            hidden: Vec::new(),
        }
    }
}

impl<'de, S: SectionKind + Deserialize<'de>> Deserialize<'de> for SectionOrder<S> {
    /// Keeps what can be read; see the module notes for how gaps are filled.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let stored = Stored::<S>::deserialize(value).unwrap_or_else(|e| {
            log::warn!("a stored section order was unusable; using the usual one: {e}");
            Stored::default()
        });
        Ok(Self::from_stored(stored.order, stored.hidden))
    }
}

impl<S: SectionKind> SectionOrder<S> {
    /// Builds the order from stored lists, tidied up (see the module notes).
    pub fn from_stored(order: Vec<S>, hidden: Vec<S>) -> Self {
        let mut this = Self {
            order: Vec::new(),
            hidden: Vec::new(),
        };
        for section in order {
            if !this.order.contains(&section) {
                this.order.push(section);
            }
        }
        this.fill_gaps();
        for section in hidden {
            this.set_shown(section, false);
        }
        this
    }

    /// Every section, top to bottom, shown or not.
    pub fn sections(&self) -> &[S] {
        &self.order
    }

    /// The hidden sections, as stored.
    pub fn hidden(&self) -> &[S] {
        &self.hidden
    }

    /// The sections shown, top to bottom.
    pub fn shown(&self) -> Vec<S> {
        self.order
            .iter()
            .copied()
            .filter(|section| self.is_shown(*section))
            .collect()
    }

    /// Whether `section` is shown.
    pub fn is_shown(&self, section: S) -> bool {
        !self.hidden.contains(&section)
    }

    /// Shows or hides `section`.
    pub fn set_shown(&mut self, section: S, shown: bool) {
        self.hidden.retain(|s| *s != section);
        if !shown {
            self.hidden.push(section);
        }
    }

    /// Shows every section again.
    pub fn show_all(&mut self) {
        self.hidden.clear();
    }

    /// Whether `section` can move one place `step` (the settings page lists every section).
    pub fn can_move(&self, section: S, step: Step) -> bool {
        self.neighbour(section, step, false).is_some()
    }

    /// Moves `section` one place `step`, past whatever is there, shown or not (the settings
    /// page's arrows).
    pub fn move_section(&mut self, section: S, step: Step) {
        if let Some(target) = self.neighbour(section, step, false) {
            self.move_next_to(section, target, step);
        }
    }

    /// Whether `section` can move past a shown section `step` (a heading's own menu).
    pub fn can_move_among_shown(&self, section: S, step: Step) -> bool {
        self.neighbour(section, step, true).is_some()
    }

    /// Moves `section` past the next *shown* section `step`, so the page visibly changes even
    /// when a hidden section sits between them (a heading's own menu).
    pub fn move_among_shown(&mut self, section: S, step: Step) {
        if let Some(target) = self.neighbour(section, step, true) {
            self.move_next_to(section, target, step);
        }
    }

    /// The section next to `section` going `step`, skipping hidden ones if `shown_only`.
    fn neighbour(&self, section: S, step: Step, shown_only: bool) -> Option<S> {
        let at = self.order.iter().position(|s| *s == section)?;
        let usable = |s: &&S| !shown_only || self.is_shown(**s);
        match step {
            Step::Up => self.order[..at].iter().rev().find(usable).copied(),
            Step::Down => self.order[at + 1..].iter().find(usable).copied(),
        }
    }

    /// Takes `section` out and puts it just before (`Up`) or just after (`Down`) `target`.
    fn move_next_to(&mut self, section: S, target: S, step: Step) {
        self.order.retain(|s| *s != section);
        let Some(at) = self.order.iter().position(|s| *s == target) else {
            self.order.push(section);
            return;
        };
        let at = match step {
            Step::Up => at,
            Step::Down => at + 1,
        };
        self.order.insert(at, section);
    }

    /// Puts each section missing from the order back: just after the section that usually comes
    /// before it, or first when none does.
    fn fill_gaps(&mut self) {
        for (n, &section) in S::ALL.iter().enumerate() {
            if self.order.contains(&section) {
                continue;
            }
            let at = S::ALL[..n]
                .iter()
                .rev()
                .find_map(|earlier| self.order.iter().position(|s| s == earlier))
                .map_or(0, |index| index + 1);
            self.order.insert(at, section);
        }
    }
}
