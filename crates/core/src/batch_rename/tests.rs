//! Tests for the batch rename rules and the problems new names can have.

use super::*;

fn file(path: &str) -> Item {
    Item {
        path: path.into(),
        is_folder: false,
        date: "2026-08-11".to_owned(),
    }
}

fn folder(path: &str) -> Item {
    Item {
        is_folder: true,
        ..file(path)
    }
}

/// The names `rules` gives to files with these names (unchanged ones as they were).
fn named(rules: &Rules, olds: &[&str]) -> Vec<String> {
    let items: Vec<Item> = olds.iter().map(|n| file(&format!(r"C:\p\{n}"))).collect();
    let new = rules.new_names(&items).unwrap_or_else(|e| panic!("{e}"));
    new.into_iter()
        .zip(olds)
        .map(|(new, old)| new.unwrap_or_else(|| (*old).to_owned()))
        .collect()
}

#[test]
fn no_rules_change_nothing() {
    let items = [file(r"C:\p\ odd  name .JPG"), folder(r"C:\p\v1.2")];
    assert_eq!(Rules::default().new_names(&items), Ok(vec![None, None]));
}

#[test]
fn find_and_replace_leaves_the_ending_alone() {
    let mut rules = Rules {
        find: "img_".to_owned(),
        replace: "Holiday ".to_owned(),
        ..Rules::default()
    };
    assert_eq!(named(&rules, &["IMG_1.JPG"]), ["Holiday 1.JPG"]);
    rules.match_case = true;
    assert_eq!(named(&rules, &["IMG_1.JPG"]), ["IMG_1.JPG"]);
    let jpg = Rules {
        find: "jpg".to_owned(),
        replace: "x".to_owned(),
        ..Rules::default()
    };
    assert_eq!(named(&jpg, &["my jpg.jpg"]), ["my x.jpg"]);
}

#[test]
fn taking_a_word_out_tidies_the_ends_but_untouched_names_keep_theirs() {
    let rules = Rules {
        find: "final".to_owned(),
        ..Rules::default()
    };
    assert_eq!(
        named(&rules, &["beach house final.jpg", " notes .txt"]),
        ["beach house.jpg", " notes .txt"]
    );
}

#[test]
fn plain_text_is_never_a_pattern() {
    let rules = Rules {
        find: "(2)".to_owned(),
        replace: "$1.$$".to_owned(),
        ..Rules::default()
    };
    assert_eq!(
        named(&rules, &["a (2).txt", "a 2.txt"]),
        ["a $1.$$.txt", "a 2.txt"]
    );
}

#[test]
fn patterns_can_use_what_they_found() {
    let rules = Rules {
        find: r"(\d+)-(\w+)".to_owned(),
        replace: "$2_$1x$$$9$".to_owned(),
        pattern: true,
        ..Rules::default()
    };
    assert_eq!(named(&rules, &["12-may.txt"]), ["may_12x$$.txt"]);
    let half = Rules {
        find: "(".to_owned(),
        ..rules
    };
    assert_eq!(half.new_names(&[file(r"C:\a")]), Err(BadPattern));
}

#[test]
fn letters_change_as_asked() {
    let with = |letters| {
        let rules = Rules {
            letters,
            ..Rules::default()
        };
        named(&rules, &["don't PANIC_now (été).TXT"])[0].clone()
    };
    assert_eq!(with(Letters::Small), "don't panic_now (été).TXT");
    assert_eq!(with(Letters::Capitals), "DON'T PANIC_NOW (ÉTÉ).TXT");
    assert_eq!(with(Letters::EachWord), "Don't Panic_Now (Été).TXT");
    assert_eq!(with(Letters::FirstWord), "Don't panic_now (été).TXT");
}

#[test]
fn numbers_and_dates_go_where_asked() {
    let rules = Rules {
        number: Placing::After,
        start: 9,
        date: Placing::Before,
        ending: Ending::Small,
        ..Rules::default()
    };
    assert_eq!(
        named(&rules, &["a.JPG", "b.JPG"]),
        ["2026-08-11 a 09.jpg", "2026-08-11 b 10.jpg"]
    );
    // The whole name replaced by a number: no stray space, and one number only.
    let mut numbers = Rules {
        find: "^.*$".to_owned(),
        pattern: true,
        number: Placing::Before,
        digits: 3,
        ..Rules::default()
    };
    assert_eq!(named(&numbers, &["a.JPG"]), ["001.JPG"]);
    numbers.digits = 0;
    assert_eq!(named(&numbers, &["a.JPG"]), ["1.JPG"]);
}

#[test]
fn a_folders_whole_name_is_its_name() {
    let rules = Rules {
        ending: Ending::Capitals,
        number: Placing::After,
        ..Rules::default()
    };
    let new = rules.new_names(&[folder(r"C:\p\v1.beta")]);
    assert_eq!(new, Ok(vec![Some("v1.beta 01".to_owned())]));
}

/// The problems of giving `items` these names (empty: unchanged), in folders holding `on_disk`.
fn problems(items: Vec<Item>, new: &[&str], on_disk: &[&[&str]]) -> Vec<Option<Problem>> {
    let batch = Batch::new(items);
    let names: Vec<Option<String>> = new
        .iter()
        .map(|n| (!n.is_empty()).then(|| (*n).to_owned()))
        .collect();
    let mut taken = Taken::default();
    for folder in on_disk {
        taken.add_folder(folder.iter());
    }
    batch.problems(&names, &taken)
}

#[test]
fn clashing_names_are_found_whatever_their_letter_case() {
    let items = || vec![file(r"C:\p\a"), file(r"C:\p\b"), file(r"C:\p\c")];
    let disk: &[&[&str]] = &[&["a", "b", "c", "Other"]];
    let (twice, taken) = (Some(Problem::SameTwice), Some(Problem::Taken));
    assert_eq!(
        problems(items(), &["x", "X", "other"], disk),
        [twice.clone(), twice.clone(), taken]
    );
    // Onto an item that isn't renamed.
    assert_eq!(problems(items(), &["b", "", ""], disk), [twice, None, None]);
    // Only letter case changing, and names moving round among the items, are fine.
    assert_eq!(
        problems(items(), &["A", "c", "b"], disk),
        [None, None, None]
    );
}

#[test]
fn the_same_name_in_two_folders_is_no_clash() {
    let items = vec![file(r"C:\p\a"), file(r"C:\q\b")];
    assert_eq!(
        problems(items, &["x", "x"], &[&["a"], &["b", "a"]]),
        [None, None]
    );
}

#[test]
fn bad_names_and_items_inside_a_renamed_folder_are_refused() {
    let items = || vec![folder(r"C:\p\sub"), file(r"C:\p\Sub\in\a.txt")];
    let disk: &[&[&str]] = &[&["sub"], &["a.txt"]];
    assert_eq!(
        problems(items(), &["new", "b?.txt"], disk)[1],
        Some(Problem::BadName(BadName::BadCharacter('?')))
    );
    assert_eq!(
        problems(items(), &["new", "b.txt"], disk),
        [None, Some(Problem::FolderToo)]
    );
    assert_eq!(problems(items(), &["", "b.txt"], disk), [None, None]);
}
