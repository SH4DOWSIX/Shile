//! How the user has arranged the Home page: the order of its sections (Favorites, Drives,
//! Recent files) and which are hidden. The order and hiding work as the sidebar's do (the shared
//! [`SectionOrder`]).
//!
//! Kept in the settings file as `{"order":["recent","favorites","drives"],"hidden":["drives"]}`.
//! Hiding Recent files also means Shile doesn't read Windows' Recent list at all.

use serde::{Deserialize, Serialize};

use crate::section_order::{SectionKind, SectionOrder};

/// A section of the Home page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeSection {
    /// A tile per favorite folder.
    Favorites,
    /// A tile per drive, with its free space.
    Drives,
    /// The files opened lately, from Windows' Recent list.
    Recent,
}

impl SectionKind for HomeSection {
    const ALL: &'static [Self] = &[Self::Favorites, Self::Drives, Self::Recent];
}

/// The Home page's arrangement.
pub type HomeLayout = SectionOrder<HomeSection>;

#[cfg(test)]
mod tests {
    use super::HomeSection::{Drives, Favorites, Recent};
    use super::*;
    use crate::section_order::Step;

    fn read(json: &str) -> HomeLayout {
        serde_json::from_str(json).unwrap_or_default()
    }

    #[test]
    fn starts_with_every_section_in_the_usual_order() {
        let layout = HomeLayout::default();
        assert_eq!(layout.sections(), [Favorites, Drives, Recent]);
        assert_eq!(layout.shown(), [Favorites, Drives, Recent]);
    }

    #[test]
    fn round_trips_through_json() {
        let mut layout = HomeLayout::default();
        layout.move_section(Recent, Step::Up);
        layout.move_section(Recent, Step::Up);
        layout.set_shown(Drives, false);
        let json = serde_json::to_string(&layout).unwrap_or_default();
        assert_eq!(
            json,
            r#"{"order":["recent","favorites","drives"],"hidden":["drives"]}"#
        );
        assert_eq!(read(&json), layout);
    }

    #[test]
    fn reading_drops_unknowns_and_repeats_and_fills_gaps() {
        let layout = read(r#"{"order":["drives","moon","drives"],"hidden":["sun","recent"]}"#);
        // Favorites usually comes first; Recent goes back after Drives, as usual.
        assert_eq!(layout.sections(), [Favorites, Drives, Recent]);
        assert_eq!(layout.shown(), [Favorites, Drives]);
        let layout = read(r#"{"order":["recent","drives"]}"#);
        assert_eq!(layout.sections(), [Favorites, Recent, Drives]);
        assert_eq!(read(r#""nonsense""#), HomeLayout::default());
        assert_eq!(read("{}"), HomeLayout::default());
    }

    #[test]
    fn a_headings_menu_moves_past_hidden_sections() {
        let mut layout = HomeLayout::default();
        layout.set_shown(Drives, false);
        assert!(!layout.can_move_among_shown(Favorites, Step::Up));
        assert!(layout.can_move_among_shown(Favorites, Step::Down));
        layout.move_among_shown(Favorites, Step::Down);
        assert_eq!(layout.sections(), [Drives, Recent, Favorites]);
        assert_eq!(layout.shown(), [Recent, Favorites]);
        assert!(!layout.can_move_among_shown(Favorites, Step::Down));
        layout.show_all();
        assert_eq!(layout.shown(), [Drives, Recent, Favorites]);
    }
}
