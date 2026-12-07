//! Tests for [`Tabs`]: opening, choosing, closing, pinning and moving tabs.

use super::*;

/// A row holding the given names, the first active.
fn row(names: &[&'static str]) -> Tabs<&'static str> {
    let mut tabs = Tabs::new(names[0]);
    for name in &names[1..] {
        tabs.open_at_end(name);
    }
    tabs.activate(0);
    tabs
}

fn names(tabs: &Tabs<&'static str>) -> Vec<&'static str> {
    tabs.iter().copied().collect()
}

// ─── Opening, choosing and closing (task 1)

#[test]
fn a_new_tab_goes_at_the_end_and_becomes_active() {
    let mut tabs = row(&["a", "b"]);
    assert_eq!(tabs.open_at_end("c"), 2);
    assert_eq!(names(&tabs), ["a", "b", "c"]);
    assert_eq!(*tabs.active(), "c");
}

#[test]
fn tabs_opened_beside_keep_their_order_and_stay_in_the_background() {
    let mut tabs = row(&["a", "z"]);
    tabs.open_beside("b");
    tabs.open_beside("c");
    assert_eq!(names(&tabs), ["a", "b", "c", "z"]);
    assert_eq!(*tabs.active(), "a");
}

#[test]
fn choosing_another_tab_starts_a_new_run_beside_it() {
    let mut tabs = row(&["a", "z"]);
    tabs.open_beside("b");
    tabs.activate(2); // z
    tabs.activate(0); // back to a: the run starts again right after it
    tabs.open_beside("c");
    assert_eq!(names(&tabs), ["a", "c", "b", "z"]);
}

#[test]
fn closing_a_tab_opened_beside_keeps_the_next_one_in_order() {
    let mut tabs = row(&["a", "z"]);
    tabs.open_beside("b");
    tabs.open_beside("c");
    assert_eq!(tabs.close(1), Close::Closed("b"));
    tabs.open_beside("d");
    assert_eq!(names(&tabs), ["a", "c", "d", "z"]);
}

#[test]
fn closing_the_active_tab_moves_right_then_left_at_the_end() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.activate(1);
    assert_eq!(tabs.close(1), Close::Closed("b"));
    assert_eq!(*tabs.active(), "c");
    assert_eq!(tabs.close(1), Close::Closed("c"));
    assert_eq!(*tabs.active(), "a");
}

#[test]
fn closing_a_tab_left_of_the_active_one_keeps_it_active() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.activate(2);
    assert_eq!(tabs.close(0), Close::Closed("a"));
    assert_eq!(*tabs.active(), "c");
    assert_eq!(tabs.active_index(), 1);
}

#[test]
fn closing_a_tab_right_of_the_active_one_keeps_it_active() {
    let mut tabs = row(&["a", "b", "c"]);
    assert_eq!(tabs.close(2), Close::Closed("c"));
    assert_eq!(*tabs.active(), "a");
}

#[test]
fn the_last_tab_cannot_be_closed() {
    let mut tabs = Tabs::new("a");
    assert_eq!(tabs.close(0), Close::WasLast);
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.close(5), Close::NoSuchTab);
}

#[test]
fn next_and_previous_wrap_around() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.activate_previous();
    assert_eq!(*tabs.active(), "c");
    tabs.activate_next();
    assert_eq!(*tabs.active(), "a");
    tabs.activate_next();
    assert_eq!(*tabs.active(), "b");
}

#[test]
fn numbers_pick_tabs_and_nine_is_the_last() {
    let mut tabs = row(&["a", "b", "c"]);
    assert!(tabs.activate_number(2));
    assert_eq!(*tabs.active(), "b");
    assert!(tabs.activate_number(9));
    assert_eq!(*tabs.active(), "c");
    assert!(!tabs.activate_number(5));
    assert_eq!(*tabs.active(), "c");
    assert!(!tabs.activate_number(0));
}

#[test]
fn one_tab_cycles_to_itself() {
    let mut tabs = Tabs::new("a");
    tabs.activate_next();
    tabs.activate_previous();
    assert_eq!(*tabs.active(), "a");
    assert!(tabs.activate_number(9));
}

// ─── Moving (task 3)

#[test]
fn moving_a_tab_right_and_left() {
    let mut tabs = row(&["a", "b", "c", "d"]);
    assert_eq!(tabs.move_tab(0, 2), Some(2));
    assert_eq!(names(&tabs), ["b", "c", "a", "d"]);
    assert_eq!(tabs.move_tab(3, 0), Some(0));
    assert_eq!(names(&tabs), ["d", "b", "c", "a"]);
    assert_eq!(tabs.move_tab(9, 0), None);
}

#[test]
fn the_active_tab_stays_active_when_tabs_move_around_it() {
    let mut tabs = row(&["a", "b", "c", "d"]);
    tabs.activate(1); // b
    tabs.move_tab(0, 3); // a jumps over b
    assert_eq!(*tabs.active(), "b");
    tabs.move_tab(3, 0); // and back
    assert_eq!(*tabs.active(), "b");
    tabs.move_tab(1, 3); // b itself moves
    assert_eq!(*tabs.active(), "b");
    assert_eq!(tabs.active_index(), 3);
}

#[test]
fn a_move_past_the_end_lands_last() {
    let mut tabs = row(&["a", "b", "c"]);
    assert_eq!(tabs.move_tab(0, 99), Some(2));
    assert_eq!(names(&tabs), ["b", "c", "a"]);
}

#[test]
fn tabs_stay_in_their_group_when_moved() {
    let mut tabs = row(&["p", "q", "a", "b"]);
    tabs.pin(0);
    tabs.pin(1);
    // An unpinned tab can't go among the pinned ones...
    assert_eq!(tabs.move_tab(3, 0), Some(2));
    assert_eq!(names(&tabs), ["p", "q", "b", "a"]);
    // ...and a pinned one can't leave them.
    assert_eq!(tabs.move_tab(0, 3), Some(1));
    assert_eq!(names(&tabs), ["q", "p", "b", "a"]);
}

// ─── Pinning (task 3)

#[test]
fn pinning_moves_a_tab_to_the_end_of_the_pinned_ones() {
    let mut tabs = row(&["a", "b", "c"]);
    assert_eq!(tabs.pin(2), Some(0));
    assert_eq!(tabs.pin(2), Some(1));
    assert_eq!(names(&tabs), ["c", "b", "a"]);
    assert_eq!(tabs.pinned_count(), 2);
    assert!(tabs.is_pinned(1));
    assert!(!tabs.is_pinned(2));
    assert_eq!(*tabs.active(), "a");
}

#[test]
fn unpinning_moves_a_tab_to_the_start_of_the_unpinned_ones() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.pin(0);
    tabs.pin(1);
    assert_eq!(tabs.unpin(0), Some(1));
    assert_eq!(names(&tabs), ["b", "a", "c"]);
    assert_eq!(tabs.pinned_count(), 1);
    // Unpinning an unpinned tab, or pinning a pinned one, changes nothing.
    assert_eq!(tabs.unpin(2), Some(2));
    assert_eq!(tabs.pin(0), Some(0));
    assert_eq!(names(&tabs), ["b", "a", "c"]);
    assert_eq!(tabs.pin(7), None);
}

#[test]
fn closing_a_pinned_tab_shrinks_the_pinned_group() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.pin(0);
    tabs.pin(1);
    tabs.activate(2);
    assert_eq!(tabs.close(0), Close::Closed("a"));
    assert_eq!(tabs.pinned_count(), 1);
    assert_eq!(*tabs.active(), "c");
}

#[test]
fn tabs_opened_beside_a_pinned_tab_go_after_all_pinned_ones() {
    let mut tabs = row(&["p", "q", "z"]);
    tabs.pin(0);
    tabs.pin(1);
    tabs.activate(0);
    tabs.open_beside("a");
    tabs.open_beside("b");
    assert_eq!(names(&tabs), ["p", "q", "a", "b", "z"]);
    assert_eq!(tabs.pinned_count(), 2);
}

// ─── Inserting (duplicate and reopen; task 3)

#[test]
fn inserting_puts_a_tab_in_place_and_chooses_it() {
    let mut tabs = row(&["a", "b"]);
    assert_eq!(tabs.insert(1, "x", false), 1);
    assert_eq!(names(&tabs), ["a", "x", "b"]);
    assert_eq!(*tabs.active(), "x");
    assert_eq!(tabs.insert(99, "y", false), 3);
}

#[test]
fn inserting_respects_the_pinned_group() {
    let mut tabs = row(&["p", "a"]);
    tabs.pin(0);
    // Unpinned: not among the pinned.
    assert_eq!(tabs.insert(0, "x", false), 1);
    // Pinned: among them, at most just after the last.
    assert_eq!(tabs.insert(5, "q", true), 1);
    assert_eq!(names(&tabs), ["p", "q", "x", "a"]);
    assert_eq!(tabs.pinned_count(), 2);
}

// ─── Closing several (task 3)

#[test]
fn close_others_keeps_the_pinned_tabs_and_the_chosen_one() {
    let mut tabs = row(&["p", "a", "b", "c"]);
    tabs.pin(0);
    let removed = tabs.close_others(2);
    assert_eq!(removed, [(1, "a"), (3, "c")]);
    assert_eq!(names(&tabs), ["p", "b"]);
    assert_eq!(*tabs.active(), "b");
}

#[test]
fn close_others_from_a_pinned_tab_closes_every_unpinned_one() {
    let mut tabs = row(&["p", "a", "b"]);
    tabs.pin(0);
    tabs.activate(2);
    assert_eq!(tabs.close_others(0).len(), 2);
    assert_eq!(names(&tabs), ["p"]);
    assert_eq!(*tabs.active(), "p");
    assert!(tabs.close_others(5).is_empty());
}

#[test]
fn close_to_the_right_keeps_the_active_tab_if_it_survives() {
    let mut tabs = row(&["a", "b", "c", "d"]);
    tabs.activate(0);
    assert_eq!(tabs.close_to_right(1), [(2, "c"), (3, "d")]);
    assert_eq!(names(&tabs), ["a", "b"]);
    assert_eq!(*tabs.active(), "a");
}

#[test]
fn close_to_the_right_moves_to_the_chosen_tab_if_the_active_one_went() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.activate(2);
    tabs.close_to_right(0);
    assert_eq!(names(&tabs), ["a"]);
    assert_eq!(*tabs.active(), "a");
    assert!(tabs.close_to_right(0).is_empty());
}

#[test]
fn close_to_the_right_of_a_pinned_tab_leaves_the_other_pinned_ones() {
    let mut tabs = row(&["p", "q", "a"]);
    tabs.pin(0);
    tabs.pin(1);
    tabs.activate(2);
    assert_eq!(tabs.close_to_right(0), [(2, "a")]);
    assert_eq!(names(&tabs), ["p", "q"]);
    assert_eq!(*tabs.active(), "p");
}

// ─── A tab dropped in from another window (task 15b)

#[test]
fn drop_index_goes_before_the_first_tab_past_the_mouse() {
    let middles = [50., 150., 250.];
    assert_eq!(drop_index(&middles, 10.), 0);
    assert_eq!(drop_index(&middles, 60.), 1);
    assert_eq!(drop_index(&middles, 150.), 2);
    assert_eq!(drop_index(&middles, 900.), 3);
    assert_eq!(drop_index(&[], 40.), 0);
}

#[test]
fn a_dropped_tab_stays_in_its_group() {
    let mut tabs = row(&["a", "b", "c"]);
    tabs.pin(0);
    // An unpinned tab dropped before the pinned one goes just after it.
    assert_eq!(
        tabs.insert(drop_index(&[20., 100., 200.], 0.), "new", false),
        1
    );
    // A pinned one dropped at the end goes after the other pinned tab.
    assert_eq!(tabs.insert(drop_index(&[20.], 500.), "pin", true), 1);
    assert_eq!(names(&tabs), ["a", "pin", "new", "b", "c"]);
}
