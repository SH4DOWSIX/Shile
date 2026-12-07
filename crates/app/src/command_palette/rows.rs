//! What the palette lists for what's typed: each section that has matches gets its heading, then
//! its matches, best first ([`shile_core::ranking`]). Sections keep a fixed order (commands,
//! workspaces, favorites, recent folders); a section with no match disappears. While nothing is typed,
//! everything is listed in its own order.

use shile_core::ranking::{Candidate, rank};

/// The palette's sections, in the order shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Commands,
    Workspaces,
    Favorites,
    Recent,
}

impl Section {
    const ORDER: [Self; 4] = [
        Self::Commands,
        Self::Workspaces,
        Self::Favorites,
        Self::Recent,
    ];
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A section's heading.
    Heading(Section),
    /// The entry at `entry`, with the characters of its name that matched.
    Item { entry: usize, positions: Vec<usize> },
}

/// The rows for `query`, given each entry's section, name and other words that also find it.
pub fn arrange(query: &str, entries: &[(Section, Candidate<'_>)]) -> Vec<Row> {
    let mut rows = Vec::new();
    for section in Section::ORDER {
        let members: Vec<usize> = (0..entries.len())
            .filter(|&i| entries[i].0 == section)
            .collect();
        let candidates: Vec<Candidate<'_>> = members.iter().map(|&i| entries[i].1).collect();
        let ranked = rank(query, &candidates);
        if ranked.is_empty() {
            continue;
        }
        rows.push(Row::Heading(section));
        rows.extend(ranked.into_iter().map(|r| Row::Item {
            entry: members[r.index],
            positions: r.positions,
        }));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn named(name: &'static str) -> Candidate<'static> {
        Candidate { name, extra: "" }
    }

    const ENTRIES: [(Section, Candidate<'static>); 5] = [
        (Section::Commands, named("New tab")),
        (Section::Commands, named("Show hidden items")),
        (Section::Favorites, named("Desktop")),
        (Section::Recent, named("Downloads")),
        (Section::Commands, named("Close tab")),
    ];

    fn shown(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Heading(section) => format!("# {section:?}"),
                Row::Item { entry, .. } => ENTRIES[*entry].1.name.to_owned(),
            })
            .collect()
    }

    #[test]
    fn nothing_typed_lists_every_section_in_order() {
        assert_eq!(
            shown(&arrange("", &ENTRIES)),
            [
                "# Commands",
                "New tab",
                "Show hidden items",
                "Close tab",
                "# Favorites",
                "Desktop",
                "# Recent",
                "Downloads",
            ]
        );
    }

    #[test]
    fn sections_without_a_match_disappear() {
        assert_eq!(
            shown(&arrange("tab", &ENTRIES)),
            ["# Commands", "New tab", "Close tab"]
        );
        assert_eq!(
            shown(&arrange("d", &ENTRIES)),
            [
                "# Commands",
                "Show hidden items",
                "# Favorites",
                "Desktop",
                "# Recent",
                "Downloads"
            ]
        );
        assert!(arrange("zzz", &ENTRIES).is_empty());
    }

    #[test]
    fn items_carry_the_matched_letters() {
        let rows = arrange("desk", &ENTRIES);
        assert_eq!(
            rows[1],
            Row::Item {
                entry: 2,
                positions: vec![0, 1, 2, 3]
            }
        );
    }
}
