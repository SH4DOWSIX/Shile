//! How the user has arranged the sidebar (Phase 2 task 7): the order of its sections
//! (FAVORITES, TAGS, DRIVES, NETWORK), which sections are hidden or collapsed to just their heading, and
//! which single places (a drive, a network computer or saved location) are hidden.
//!
//! Kept in the settings file as `{"order":["drives","favorites","network"],
//! "hidden_sections":["network"],"collapsed_sections":["tags"],"hidden_places":["E:\\"]}`. The sections' order and hiding are
//! the shared [`SectionOrder`] (forgiving reading, every section always has a place).
//!
//! Hiding only changes what the sidebar shows: the drive or computer is untouched, and the
//! settings page lists everything hidden so it can be brought back. Favorites aren't hidden one
//! by one: they're removed from the list instead (`crate::favorites`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::lenient::lenient_list;
use crate::navigation::Location;
pub use crate::section_order::Step;
use crate::section_order::{SectionKind, SectionOrder};

/// A section of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// The user's favorite folders.
    Favorites,
    /// The colour tags.
    Tags,
    /// Drives, each with its folder tree.
    Drives,
    /// Saved network locations and computers on the network.
    Network,
}

impl SectionKind for Section {
    const ALL: &'static [Self] = &[
        Section::Favorites,
        Section::Tags,
        Section::Drives,
        Section::Network,
    ];
}

/// The sidebar's arrangement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarLayout {
    /// The sections' order and which are hidden.
    sections: SectionOrder<Section>,
    /// Sections showing only their heading. Kept apart from hiding: a section hidden and shown
    /// again is as it was.
    collapsed: Vec<Section>,
    /// Places not shown, by their full path (`E:\`, `\nas`).
    hidden_places: Vec<String>,
}

/// The layout as stored, before it's tidied up.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Stored {
    #[serde(deserialize_with = "lenient_list")]
    order: Vec<Section>,
    #[serde(deserialize_with = "lenient_list")]
    hidden_sections: Vec<Section>,
    #[serde(deserialize_with = "lenient_list")]
    collapsed_sections: Vec<Section>,
    #[serde(deserialize_with = "lenient_list")]
    hidden_places: Vec<String>,
}

impl Serialize for SidebarLayout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Stored {
            order: self.sections.sections().to_vec(),
            hidden_sections: self.sections.hidden().to_vec(),
            collapsed_sections: self.collapsed.clone(),
            hidden_places: self.hidden_places.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SidebarLayout {
    /// Keeps what can be read; see the module notes for how gaps are filled.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let stored = Stored::deserialize(value).unwrap_or_else(|e| {
            log::warn!("the stored sidebar layout was unusable; using the usual one: {e}");
            Stored::default()
        });
        let mut layout = Self {
            sections: SectionOrder::from_stored(stored.order, stored.hidden_sections),
            collapsed: Vec::new(),
            hidden_places: Vec::new(),
        };
        for section in stored.collapsed_sections {
            layout.set_collapsed(section, true);
        }
        for path in stored.hidden_places {
            if !layout.hides_path(&path) {
                layout.hidden_places.push(path);
            }
        }
        Ok(layout)
    }
}

impl SidebarLayout {
    /// The sections' order and which are hidden.
    pub fn order(&self) -> &SectionOrder<Section> {
        &self.sections
    }

    /// The same, to change.
    pub fn order_mut(&mut self) -> &mut SectionOrder<Section> {
        &mut self.sections
    }

    /// Every section, top to bottom, shown or not.
    pub fn sections(&self) -> &[Section] {
        self.sections.sections()
    }

    /// The sections the sidebar shows, top to bottom.
    pub fn shown(&self) -> Vec<Section> {
        self.sections.shown()
    }

    /// Whether `section` is shown.
    pub fn is_shown(&self, section: Section) -> bool {
        self.sections.is_shown(section)
    }

    /// Shows or hides `section`.
    pub fn set_shown(&mut self, section: Section, shown: bool) {
        self.sections.set_shown(section, shown);
    }

    /// Whether `section` is collapsed to just its heading.
    pub fn is_collapsed(&self, section: Section) -> bool {
        self.collapsed.contains(&section)
    }

    /// Collapses `section` to just its heading, or opens it again.
    pub fn set_collapsed(&mut self, section: Section, collapsed: bool) {
        self.collapsed.retain(|&s| s != section);
        if collapsed {
            self.collapsed.push(section);
        }
    }

    /// Whether what's in `section` can be seen: it's shown and not collapsed.
    pub fn is_open(&self, section: Section) -> bool {
        self.is_shown(section) && !self.is_collapsed(section)
    }

    /// Shows every section again.
    pub fn show_all_sections(&mut self) {
        self.sections.show_all();
    }

    /// Whether `section` can move one place `step` (the settings page lists every section).
    pub fn can_move(&self, section: Section, step: Step) -> bool {
        self.sections.can_move(section, step)
    }

    /// Moves `section` one place `step`, past whatever is there, shown or not.
    pub fn move_section(&mut self, section: Section, step: Step) {
        self.sections.move_section(section, step);
    }

    /// Whether `section` can move past a shown section `step` (the sidebar's own menu).
    pub fn can_move_among_shown(&self, section: Section, step: Step) -> bool {
        self.sections.can_move_among_shown(section, step)
    }

    /// Moves `section` past the next *shown* section `step` (the sidebar's own menu).
    pub fn move_among_shown(&mut self, section: Section, step: Step) {
        self.sections.move_among_shown(section, step);
    }

    /// The places the user hid, as stored.
    pub fn hidden_places(&self) -> &[String] {
        &self.hidden_places
    }

    /// Whether the user hid `place` from the sidebar.
    pub fn is_place_hidden(&self, place: &Location) -> bool {
        self.hidden_places
            .iter()
            .any(|path| Location::parse(path, None).is_ok_and(|hidden| hidden.same_folder(place)))
    }

    /// Hides `place` from the sidebar (nothing happens to the place itself).
    pub fn hide_place(&mut self, place: &Location) {
        if !self.is_place_hidden(place) {
            self.hidden_places.push(place.to_string());
        }
    }

    /// Shows the hidden place stored as `path` again.
    pub fn show_place(&mut self, path: &str) {
        self.hidden_places
            .retain(|hidden| !hidden.eq_ignore_ascii_case(path));
    }

    fn hides_path(&self, path: &str) -> bool {
        self.hidden_places
            .iter()
            .any(|hidden| hidden.eq_ignore_ascii_case(path))
    }
}

#[cfg(test)]
#[path = "sidebar_layout_tests.rs"]
mod tests;
