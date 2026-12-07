//! Comparing the folders of the window's two sides (Phase 6 task 6, mockup M1). Only
//! [`copying`] changes files.
//!
//! A [`Comparison`] belongs to a window ([`crate::shell`]'s `comparing` starts and ends it) and watches
//! its two folder views. Each view works out its own rows from what both were given
//! ([`crate::explorer::Shared`], [`shile_core::compare::lines`]), so they line up. Whatever happens in
//! one view (its list changed, another order, a filter typed) is seen here and handed to the other.
//!
//! - Here: following the views. Opening a folder both sides have takes the other side along, and so
//!   does going up again; going anywhere else ends the comparison.
//! - [`copying`]: the strip's copy buttons.
//! - [`looking`]: what's inside the folders both sides have, on a helper thread.
//! - [`scrolling`]: both lists at the same place.
//! - [`strip`]: the strip above the lists.

mod copying;
mod looking;
mod scrolling;
mod strip;

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, Context, Entity, EventEmitter, Pixels, Subscription, Task, WeakEntity, Window};
use shile_core::compare::lines::{Dates, Insides, Tally, dates, folder_key};
use shile_core::compare::{Side, Verdict, opposite, pair};
use shile_core::file_ops::paths;
use shile_core::{EntryKind, Location, Visibility};

use crate::explorer::{ExplorerView, Listed, Shared, SideFacts};
use crate::file_ops;
use crate::strings::compare as text;
use looking::{Ask, Found, Stopper};
use scrolling::Together;

/// How long what's found inside folders is gathered before the lists show it.
const GATHER: Duration = Duration::from_millis(120);

/// Two folder views being compared.
pub struct Comparison {
    /// Left, then right.
    views: [WeakEntity<ExplorerView>; 2],
    /// The folders it started with: it goes no higher.
    roots: [PathBuf; 2],
    shared: Shared,
    /// The show switches, as last seen.
    visibility: Visibility,
    unreadable: bool,
    /// A copy from one side to the other is running.
    copying: bool,
    /// Where the strip starts in the window, as last drawn.
    lead: Cell<Pixels>,
    /// How often each view was asked to read its folder again (F5).
    refreshes: [u32; 2],
    /// The folders looked into (or being so), with their dates as they were asked.
    asked: HashMap<OsString, Dates>,
    stopper: Stopper,
    sender: UnboundedSender<Found>,
    scroll: Together,
    _delivery: Task<()>,
    _subscriptions: Vec<Subscription>,
}

/// The comparison is over: the window should let go of it, saying why if it wasn't asked to.
pub struct Ended(pub Option<&'static str>);

impl EventEmitter<Ended> for Comparison {}

impl Comparison {
    /// Starts comparing the folders `views` show (left, right), in the order and at the place of the
    /// list at `in_use`.
    pub fn new(
        views: [Entity<ExplorerView>; 2],
        folders: [PathBuf; 2],
        in_use: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let in_use = in_use.min(1);
        let order = views[in_use].read(cx).list_order();
        let visibility = *views[0].read(cx).visibility();
        let shared = Shared::new(folders.clone(), order);
        let scrolls = views
            .each_ref()
            .map(|view| view.read(cx).scroll_handle().clone());
        for (i, side) in Side::BOTH.into_iter().enumerate() {
            let other = scrolls[1 - i].clone();
            views[i].update(cx, |view, cx| {
                view.start_comparing(side, shared.clone(), other, cx);
            });
        }
        let (sender, receiver) = unbounded();
        let mut subscriptions: Vec<Subscription> = views
            .iter()
            .map(|view| {
                cx.observe_in(view, window, |this: &mut Self, _, window, cx| {
                    this.sync(window, cx);
                })
            })
            .collect();
        // Windows only reports changes right in the folders shown; Shile's own are known at any depth.
        subscriptions.push(file_ops::observe_changes(
            cx,
            |this: &mut Self, changed, cx| this.files_changed(changed.folders(), cx),
        ));
        let mut this = Self {
            views: views.each_ref().map(Entity::downgrade),
            roots: folders,
            shared,
            visibility,
            unreadable: false,
            copying: false,
            lead: Cell::default(),
            refreshes: [0, 0],
            asked: HashMap::new(),
            stopper: Stopper::default(),
            sender,
            scroll: Together::new(scrolls, in_use),
            _delivery: deliver(receiver, cx),
            _subscriptions: subscriptions,
        };
        this.sync(window, cx);
        this
    }

    /// Whether it compares these two views.
    pub fn compares(&self, views: [&Entity<ExplorerView>; 2]) -> bool {
        self.views.iter().zip(views).all(|(a, b)| a == b)
    }

    /// Both lists are ordinary again.
    pub fn release(&self, cx: &mut App) {
        for view in self.views.iter().filter_map(WeakEntity::upgrade) {
            view.update(cx, |view, cx| view.stop_comparing(cx));
        }
    }

    /// The window is about to be drawn, the strip `lead` from its left: both lists at the same place.
    pub fn before_frame(&self, lead: Pixels, cx: &App) {
        self.lead.set(lead);
        if self.tally(cx).is_some() {
            self.scroll.follow();
        }
    }

    fn tally(&self, cx: &App) -> Option<Tally> {
        self.views[0].upgrade()?.read(cx).compared_tally()
    }

    fn unreadable(&self) -> bool {
        self.unreadable
    }

    fn hides_same(&self) -> bool {
        self.shared.hide_same
    }

    fn toggle_same(&mut self, cx: &mut Context<Self>) {
        self.shared.hide_same = !self.shared.hide_same;
        self.hand_out(cx);
    }

    /// Gives the keyboard back to the side that had it (a button in the strip was clicked).
    fn focus_side_in_use(&self, window: &mut Window, cx: &mut App) {
        for view in self.views.iter().filter_map(WeakEntity::upgrade) {
            if view.read(cx).role().in_use {
                view.update(cx, |view, cx| view.focus_list(window, cx));
            }
        }
    }

    /// Something happened in a view: takes it in, and hands it to the other.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [Some(left), Some(right)] = self.views.each_ref().map(WeakEntity::upgrade) else {
            cx.emit(Ended(None));
            return;
        };
        let views = [left, right];
        let [Some(left), Some(right)] = views.each_ref().map(|v| v.read(cx).side_facts()) else {
            // Not at a folder, searching, or another layout was chosen.
            cx.emit(Ended(None));
            return;
        };
        let facts = [left, right];
        let moved = [0, 1].map(|i| !paths::same(&facts[i].folder, &self.shared.folders[i]));
        match moved {
            [false, false] => self.take_in(facts, cx),
            [true, true] => cx.emit(Ended(None)),
            [left_moved, _] => {
                let side = usize::from(!left_moved);
                let to = facts[side].folder.clone();
                self.go_along(side, to, &views, window, cx);
            }
        }
    }

    /// The view at `side` went to the folder `to`: the other goes along, or it's over.
    fn go_along(
        &mut self,
        side: usize,
        to: PathBuf,
        views: &[Entity<ExplorerView>; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (other, folders) = (1 - side, &self.shared.folders);
        let in_both = |name: &std::ffi::OsStr| {
            self.shared.lists.iter().all(|list| {
                list.iter().flat_map(|list| list.iter()).any(|entry| {
                    entry.kind == EntryKind::Dir && paths::same_name(&entry.real_name(), name)
                })
            })
        };
        let there = opposite(
            (&self.roots[side], &folders[side], &to),
            (&self.roots[other], &folders[other]),
            in_both,
        );
        let place = there
            .as_ref()
            .and_then(|there| Location::parse_with(there.to_str()?, None, &|_| None).ok());
        let (Some(there), Some(place)) = (there, place) else {
            cx.emit(Ended(Some(text::NO_SUCH_FOLDER)));
            return;
        };
        let mut folders = [to, there];
        if side == 1 {
            folders.swap(0, 1);
        }
        self.shared = Shared {
            hide_same: self.shared.hide_same,
            ..Shared::new(folders, self.shared.order)
        };
        self.look_afresh(cx);
        views[other].update(cx, |view, cx| view.navigate(place, window, cx));
        // Going somewhere takes the keyboard: it stays with the side being used.
        views[side].update(cx, |view, cx| view.focus_list(window, cx));
        self.hand_out(cx);
    }

    /// Both views are where they should be: takes in their lists, order and filters.
    fn take_in(&mut self, facts: [SideFacts; 2], cx: &mut Context<Self>) {
        self.unreadable = false;
        let mut look = self.visibility != facts[0].visibility;
        self.visibility = facts[0].visibility;
        let before = self.shared.order;
        for (i, facts) in facts.into_iter().enumerate() {
            match facts.listed {
                Listed::Reading => {}
                Listed::Unreadable => {
                    self.unreadable = true;
                    self.shared.lists[i] = None;
                }
                Listed::Read(list) => {
                    let known = self.shared.lists[i].replace(list.clone());
                    look |= known.is_none_or(|known| !Arc::ptr_eq(&known, &list));
                }
            }
            if facts.order != before {
                self.shared.order = facts.order;
            }
            self.shared.filters[i] = facts.filter;
            if facts.refreshes != self.refreshes[i] {
                self.refreshes[i] = facts.refreshes;
                self.look_afresh(cx);
                look = true;
            }
        }
        self.hand_out(cx);
        if look {
            self.look_inside();
        }
    }

    /// Gives both views what they work their rows out from (each ignores what it already has).
    fn hand_out(&self, cx: &mut Context<Self>) {
        for view in self.views.iter().filter_map(WeakEntity::upgrade) {
            view.update(cx, |view, cx| view.follow_comparison(&self.shared, cx));
        }
        cx.notify();
    }

    /// Forgets what's inside every folder, and stops looking.
    fn look_afresh(&mut self, cx: &mut Context<Self>) {
        self.restart_delivery(cx);
        self.asked.clear();
        self.shared.insides = Arc::default();
    }

    /// Looks into the folders both sides have that show, unless that's done (or being done) and they
    /// haven't changed since.
    fn look_inside(&mut self) {
        let [Some(left), Some(right)] = &self.shared.lists else {
            return;
        };
        let [left_dir, right_dir] = &self.shared.folders;
        let mut asks = Vec::new();
        for pair in pair(left, right) {
            let (Verdict::Pending, Some(key)) = (pair.verdict, folder_key(&pair)) else {
                continue;
            };
            let (Some(l), Some(r)) = (pair.on(Side::Left), pair.on(Side::Right)) else {
                continue;
            };
            let dates = dates(&pair);
            let shows = self.visibility.shows(l) || self.visibility.shows(r);
            if !shows || self.asked.get(&key) == Some(&dates) {
                continue;
            }
            self.asked.insert(key.clone(), dates);
            asks.push(Ask {
                key,
                dates,
                left: l.path_in(left_dir),
                right: r.path_in(right_dir),
            });
        }
        looking::look(asks, &self.stopper, self.sender.clone());
    }

    /// What was found inside some folders (what's no longer asked is ignored).
    fn found(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        let mut insides: Insides = (*self.shared.insides).clone();
        for (key, dates, inside) in found {
            if self.asked.get(&key) == Some(&dates) {
                insides.insert(key, (dates, inside));
            }
        }
        self.shared.insides = Arc::new(insides);
        self.hand_out(cx);
    }

    /// Shile changed something in `changed`: the folders compared that hold any of it are looked into
    /// again.
    fn files_changed(&mut self, changed: &[PathBuf], cx: &mut Context<Self>) {
        let touched = |key: &OsString| {
            self.shared.folders.iter().any(|folder| {
                let inside = folder.join(key);
                changed.iter().any(|c| paths::is_within(c, &inside))
            })
        };
        let stale: Vec<OsString> = self.asked.keys().filter(|k| touched(k)).cloned().collect();
        if stale.is_empty() {
            return;
        }
        // An answer already on its way may be from before the change: start again for all of them
        // not answered yet.
        let mut insides = (*self.shared.insides).clone();
        insides.retain(|key, _| !stale.contains(key));
        self.asked.retain(|key, _| insides.contains_key(key));
        self.shared.insides = Arc::new(insides);
        self.restart_delivery(cx);
        self.look_inside();
        self.hand_out(cx);
    }

    /// Stops looking, and lets go of answers on their way.
    fn restart_delivery(&mut self, cx: &mut Context<Self>) {
        self.stopper = Stopper::default();
        let (sender, receiver) = unbounded();
        self.sender = sender;
        self._delivery = deliver(receiver, cx);
    }
}

/// Hands what the helper threads find to the comparison, a bunch at a time.
fn deliver(mut receiver: UnboundedReceiver<Found>, cx: &mut Context<Comparison>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        while let Some(first) = receiver.next().await {
            cx.background_executor().timer(GATHER).await;
            let mut found = vec![first];
            while let Ok(more) = receiver.try_recv() {
                found.push(more);
            }
            if this.update(cx, |this, cx| this.found(found, cx)).is_err() {
                break;
            }
        }
    })
}
