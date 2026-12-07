//! The settings page's search: every word typed must be somewhere in a setting's name, its line,
//! its extra words, its shortcut or its category's name, in any order and without regard to case.

use gpui::App;

use super::item::{Group, Item};

/// What a search found in one category: its settings that match, under the category's name.
/// Nothing when none does.
pub fn in_category(
    words: &str,
    title: &'static str,
    groups: Vec<Group>,
    cx: &App,
) -> Option<Group> {
    let items: Vec<Item> = groups
        .into_iter()
        .flat_map(|group| {
            let heading = group.title;
            group.items.into_iter().filter(move |item| {
                let keys = item.written_keys(cx).join(" ");
                matches(
                    words,
                    &[
                        &item.title,
                        &item.about,
                        &item.keywords,
                        &keys,
                        &heading,
                        title,
                    ],
                )
            })
        })
        .collect();
    (!items.is_empty()).then(|| Group::new(title, items))
}

/// Whether every word of `words` is somewhere in `texts`.
fn matches(words: &str, texts: &[&str]) -> bool {
    let texts: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
    words
        .to_lowercase()
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn every_word_must_be_somewhere() {
        let texts = ["Row spacing", "compact height", "Ctrl+K, L", "Appearance"];
        assert!(matches("spacing", &texts));
        assert!(matches("SPACING row", &texts));
        assert!(matches("compact appear", &texts));
        assert!(matches("ctrl+k", &texts));
        assert!(!matches("row colour", &texts));
        assert!(matches("  ", &texts), "no words: everything");
    }
}
