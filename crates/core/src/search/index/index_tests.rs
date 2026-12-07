use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[test]
fn flags_round_trip_and_unknown_bits_are_refused() {
    let flags = ItemFlags::DIR.with(ItemFlags::HIDDEN);
    assert_eq!(ItemFlags::from_bits(flags.bits()), Some(flags));
    assert!(flags.contains(ItemFlags::DIR));
    assert!(!flags.contains(ItemFlags::SYSTEM));
    assert_eq!(ItemFlags::from_bits(0x80), None);
}

#[test]
fn contents_inherit_what_hides_them() {
    let hidden = ItemFlags::DIR.with(ItemFlags::HIDDEN);
    assert_eq!(hidden.for_contents(), ItemFlags::UNDER_HIDDEN);
    let protected = hidden.with(ItemFlags::SYSTEM);
    assert_eq!(protected.for_contents(), ItemFlags::UNDER_PROTECTED);
    // A plain folder inside a hidden one passes on what it inherited.
    let plain_inside = ItemFlags::DIR.with(ItemFlags::UNDER_HIDDEN);
    assert_eq!(plain_inside.for_contents(), ItemFlags::UNDER_HIDDEN);
    // System alone hides nothing.
    assert_eq!(
        ItemFlags::DIR.with(ItemFlags::SYSTEM).for_contents(),
        ItemFlags::empty()
    );
}

#[test]
fn shown_items_follow_the_switches_like_folder_views() {
    let mut entry = Entry::file("a", 1);
    for (hidden, system) in [(false, false), (true, false), (false, true), (true, true)] {
        entry.attributes.hidden = hidden;
        entry.attributes.system = system;
        for (h, p) in [(false, false), (true, false), (false, true), (true, true)] {
            let visibility = Visibility {
                hidden: h,
                protected: p,
                extensions: true,
            };
            assert_eq!(
                ItemFlags::of(&entry).shows(&visibility),
                visibility.shows(&entry)
            );
        }
    }
}

#[test]
fn times_are_kept_to_the_second() {
    assert_eq!(stored_time(None), 0);
    assert_eq!(stored_time(Some(UNIX_EPOCH)), 0);
    assert_eq!(
        stored_time(Some(UNIX_EPOCH + Duration::from_millis(1_700_000_000_999))),
        1_700_000_000
    );
    assert_eq!(
        stored_time(Some(
            UNIX_EPOCH + Duration::from_secs(u64::from(u32::MAX) + 5)
        )),
        u32::MAX
    );
}

#[test]
fn numbers_past_the_end_give_nothing() {
    let index = NameIndex::default();
    assert_eq!(index.name(3), "");
    assert_eq!(index.parent(3), None);
    assert_eq!(index.size(3), 0);
    assert_eq!(index.modified(3), None);
}
