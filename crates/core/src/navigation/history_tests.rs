//! Tests for [`super::History`].

use super::*;
use std::sync::Arc;
use std::time::Duration;

use crate::navigation::Location;
use crate::navigation::left_search::Found;
use crate::search::walk::Snapshot;
use crate::search::{Reach, ResultOrder};

fn loc(path: &str) -> Location {
    Location::parse_with(path, None, &|_| None).expect("valid path")
}

fn here(h: &History) -> String {
    h.current().to_string()
}

#[test]
fn back_and_forward_like_a_browser() {
    let mut h = History::new(loc(r"C:\"));
    assert!(!h.can_go_back() && !h.can_go_forward());
    assert!(h.navigate(loc(r"C:\Users")));
    assert!(h.navigate(loc(r"C:\Users\me")));
    assert_eq!(
        h.back().map(ToString::to_string).as_deref(),
        Some(r"C:\Users")
    );
    assert_eq!(h.back().map(ToString::to_string).as_deref(), Some(r"C:\"));
    assert_eq!(h.back(), None);
    assert_eq!(here(&h), r"C:\");
    assert_eq!(
        h.forward().map(ToString::to_string).as_deref(),
        Some(r"C:\Users")
    );
    assert!(h.can_go_back() && h.can_go_forward());
}

#[test]
fn going_somewhere_new_clears_forward() {
    let mut h = History::new(loc(r"C:\a"));
    h.navigate(loc(r"C:\b"));
    h.back();
    assert!(h.can_go_forward());
    h.navigate(loc(r"C:\c"));
    assert!(!h.can_go_forward());
    let back: Vec<String> = h.back_list().map(|s| s.place().to_string()).collect();
    assert_eq!(back, [r"C:\a"]);
}

#[test]
fn the_same_folder_is_not_added_twice() {
    let mut h = History::new(loc(r"C:\Users"));
    assert!(!h.navigate(loc(r"c:\users\")));
    assert!(!h.can_go_back());
}

#[test]
fn up_goes_to_the_parent_and_names_the_folder_left() {
    let mut h = History::new(loc(r"C:\Users\me"));
    assert_eq!(h.up().as_deref(), Some("me"));
    assert_eq!(here(&h), r"C:\Users");
    assert_eq!(h.up().as_deref(), Some("Users"));
    assert_eq!(here(&h), r"C:\");
    assert!(!h.can_go_up());
    assert_eq!(h.up(), None);
    // Up is a normal step: Back returns.
    assert_eq!(
        h.back().map(ToString::to_string).as_deref(),
        Some(r"C:\Users")
    );
}

#[test]
fn up_from_a_share_goes_to_its_computer_and_names_the_share() {
    let mut h = History::new(loc(r"\\nas\media\films"));
    assert_eq!(h.up().as_deref(), Some("films"));
    assert_eq!(h.up().as_deref(), Some("media"));
    assert_eq!(here(&h), r"\\nas");
    assert!(!h.can_go_up());
    assert_eq!(h.up(), None);
}

#[test]
fn jumping_several_steps_from_the_history_list() {
    let mut h = History::new(loc(r"C:\1"));
    for p in [r"C:\2", r"C:\3", r"C:\4"] {
        h.navigate(loc(p));
    }
    let back: Vec<String> = h.back_list().map(|s| s.place().to_string()).collect();
    assert_eq!(back, [r"C:\3", r"C:\2", r"C:\1"]);
    assert_eq!(
        h.go_back(2).map(ToString::to_string).as_deref(),
        Some(r"C:\2")
    );
    let forward: Vec<String> = h.forward_list().map(|s| s.place().to_string()).collect();
    assert_eq!(forward, [r"C:\3", r"C:\4"]);
    assert_eq!(
        h.go_forward(2).map(ToString::to_string).as_deref(),
        Some(r"C:\4")
    );
    assert_eq!(h.go_back(9), None);
    assert_eq!(h.go_back(0), None);
    assert_eq!(here(&h), r"C:\4");
}

#[test]
fn home_is_a_stop_like_any_folder() {
    let mut h = History::new(Place::Home);
    assert!(!h.can_go_up());
    assert_eq!(h.up(), None);
    assert!(h.navigate(loc(r"C:\Users")));
    assert!(h.can_go_up());
    assert_eq!(h.back(), Some(&Place::Home));
    assert!(!h.navigate(Place::Home), "already home");
    assert_eq!(
        h.forward().map(ToString::to_string).as_deref(),
        Some(r"C:\Users")
    );
    assert!(h.navigate(Place::Home));
    assert_eq!(here(&h), "Home");
    let back: Vec<String> = h.back_list().map(|s| s.place().to_string()).collect();
    assert_eq!(back, [r"C:\Users", "Home"]);
}

#[test]
fn history_is_capped() {
    let mut h = History::new(loc(r"C:\start"));
    for i in 0..250 {
        h.navigate(loc(&format!(r"C:\f{i}")));
    }
    assert_eq!(h.back_list().count(), LIMIT);
    assert_eq!(
        h.back_list()
            .last()
            .map(|s| s.place().to_string())
            .as_deref(),
        Some(r"C:\f149")
    );
}

fn search(text: &str, reach: Reach) -> LeftSearch {
    LeftSearch {
        reach,
        text: text.to_owned(),
        own_order: None,
        similar_open: None,
        cursor: None,
        found: Some(Found {
            results: Snapshot {
                as_typed: Arc::new([]),
                similar: Arc::new([]),
                folders: 0,
                unreadable: 0,
                elapsed: Duration::ZERO,
                done: true,
                capped: false,
                error: None,
                inside: None,
            },
            order: ResultOrder::default(),
            scrolled: -40.,
        }),
    }
}

#[test]
fn back_brings_the_search_back_once() {
    let mut h = History::new(loc(r"C:\docs"));
    h.leave(Some(search("garden", Reach::WholePc)));
    assert!(h.navigate(loc(r"D:\garden")));
    assert!(h.take_left().is_none(), "the folder opened has no search");
    h.leave(None);
    assert!(h.navigate(loc(r"D:\garden\plans")));
    // One Back per step.
    h.back();
    assert!(h.take_left().is_none());
    h.back();
    assert_eq!(here(&h), r"C:\docs");
    let left = h.take_left().expect("the search");
    assert_eq!(left.text, "garden");
    assert!(left.found.is_some());
    assert!(h.take_left().is_none(), "it's the view's again");
    // Forward leads into the folder, and leaves the search behind again.
    h.leave(Some(left));
    h.forward();
    assert_eq!(here(&h), r"D:\garden");
    assert!(h.back_list().next().is_some_and(|s| s.left().is_some()));
}

#[test]
fn the_folder_searched_is_a_step_on_from_its_results_but_not_from_a_filter() {
    let mut h = History::new(loc(r"C:\docs"));
    h.leave(Some(search("a", Reach::ThisFolder)));
    assert!(!h.navigate(loc(r"C:\docs")));
    h.leave(Some(search("a", Reach::Subfolders)));
    assert!(h.navigate(loc(r"C:\docs")));
    h.back();
    assert!(h.take_left().is_some());
}

#[test]
fn only_the_nearest_searches_keep_their_results() {
    let mut h = History::new(loc(r"C:\0"));
    for i in 1..=8 {
        h.leave(Some(search("x", Reach::Subfolders)));
        h.navigate(loc(&format!(r"C:\{i}")));
    }
    let kept = |h: &History| -> Vec<bool> {
        h.back_list()
            .map(|s| s.left().is_some_and(|l| l.found.is_some()))
            .collect()
    };
    assert_eq!(
        kept(&h),
        [true, true, true, true, true, false, false, false]
    );
    assert!(h.back_list().all(|s| s.left().is_some()), "the words stay");
    h.forget_found();
    assert!(kept(&h).iter().all(|kept| !kept));
}
