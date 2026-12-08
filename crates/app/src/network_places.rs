//! The NETWORK section's places, shared by the whole app: network locations saved in Windows and
//! computers found on the network (see `shile_platform::network`).
//!
//! Saved locations come from the user's own profile, so they're re-read every 30 seconds like the
//! drives. Looking for computers uses the network (safety rule S7), so it runs once when Shile
//! starts (the owner's choice, 2026-12-02; or when the user first shows a hidden NETWORK section or
//! opens a collapsed one)
//! and again only when the user presses the section's refresh button. It runs on a thread of its own and is given up after [`SEARCH_LIMIT`], so a
//! slow network never holds anything up.

use std::time::Duration;

use futures::FutureExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription};
use shile_core::network::{self, NetworkPlace};
use shile_core::sidebar_layout::Section;
use shile_platform::network as discovery;

use crate::settings;

/// How often saved locations are re-read.
const REFRESH_EVERY: Duration = Duration::from_secs(30);

/// How long a search for computers may take before Shile stops waiting for it.
const SEARCH_LIMIT: Duration = Duration::from_secs(60);

/// Where the search for computers stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Search {
    /// Not started yet.
    #[default]
    NotStarted,
    /// Looking now.
    Running,
    /// Finished (whatever was found is in the list).
    Finished,
    /// Windows couldn't look, or took too long.
    Failed,
}

/// The network places, as currently known.
#[derive(Default)]
pub struct NetworkPlaces {
    saved: Vec<NetworkPlace>,
    computers: Vec<NetworkPlace>,
    /// `saved` and `computers` together, in sidebar order.
    arranged: Vec<NetworkPlace>,
    search: Search,
    /// Starts the first search once the NETWORK section is shown, if it was hidden at start.
    _on_settings: Option<Subscription>,
}

struct GlobalNetworkPlaces(Entity<NetworkPlaces>);

impl Global for GlobalNetworkPlaces {}

impl NetworkPlaces {
    /// Creates the app-wide network places, reads the saved ones and starts looking for
    /// computers. While the user has the NETWORK section hidden, the search waits until it's
    /// shown again (it uses the network, S7).
    pub fn init(cx: &mut App) {
        let places = cx.new(|cx| {
            let mut places = NetworkPlaces::default();
            places.keep_saved_fresh(cx);
            places.search_if_open(cx);
            places._on_settings = Some(settings::observe(cx, Self::search_if_open));
            places
        });
        cx.set_global(GlobalNetworkPlaces(places));
    }

    /// The app-wide network places.
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalNetworkPlaces>().0.clone()
    }

    /// Saved locations, then computers, each by name.
    pub fn places(&self) -> &[NetworkPlace] {
        &self.arranged
    }

    /// Where the search for computers stands.
    pub fn search_state(&self) -> Search {
        self.search
    }

    /// Looks for computers again (unless a search is already running) and re-reads saved
    /// locations. For the section's refresh button.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.read_saved(cx);
        self.search(cx);
    }

    /// Reads saved locations now and then every [`REFRESH_EVERY`].
    fn keep_saved_fresh(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |places, cx| places.read_saved(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(REFRESH_EVERY).await;
                crate::background::until_window(cx).await;
            }
        })
        .detach();
    }

    /// Re-reads saved locations once.
    fn read_saved(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async { discovery::saved_locations() })
                .await;
            if this
                .update(cx, |places, cx| places.set_saved(saved, cx))
                .is_err()
            {
                log::debug!("network places were dropped while saved locations were read");
            }
        })
        .detach();
    }

    fn set_saved(&mut self, saved: Vec<NetworkPlace>, cx: &mut Context<Self>) {
        if saved != self.saved {
            self.saved = saved;
            self.rearrange(cx);
        }
    }

    /// Starts the first search for computers, if there hasn't been one and the NETWORK section is
    /// shown and not collapsed.
    fn search_if_open(&mut self, cx: &mut Context<Self>) {
        if self.search == Search::NotStarted
            && settings::current(cx).sidebar.is_open(Section::Network)
        {
            self.search(cx);
        }
    }

    /// Starts looking for computers on a thread of its own, unless a search is running.
    fn search(&mut self, cx: &mut Context<Self>) {
        if self.search == Search::Running {
            return;
        }
        let (sender, receiver) = futures::channel::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("network-discovery".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let found = discovery::find_computers();
                log::debug!("network discovery took {:?}", started.elapsed());
                // The receiver is gone if the app closed or Shile stopped waiting: nothing to do.
                if sender.send(found).is_err() {}
            });
        if let Err(e) = spawned {
            log::warn!("could not start looking for computers: {e}");
            self.search = Search::Failed;
            cx.notify();
            return;
        }
        self.search = Search::Running;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let limit = cx.background_executor().timer(SEARCH_LIMIT);
            let outcome = futures::select! {
                found = receiver.fuse() => found.ok(),
                () = limit.fuse() => None,
            };
            let updated = this.update(cx, |places, cx| places.finish_search(outcome, cx));
            if updated.is_err() {
                log::debug!("network places were dropped during a search");
            }
        })
        .detach();
    }

    /// Takes a search's result: the computers found, Windows' error, or `None` if it took too long.
    fn finish_search(
        &mut self,
        outcome: Option<Result<Vec<NetworkPlace>, discovery::DiscoveryError>>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Some(Ok(computers)) => {
                self.computers = computers;
                self.search = Search::Finished;
            }
            Some(Err(e)) => {
                log::warn!("could not look for computers on the network: {e}");
                self.search = Search::Failed;
            }
            None => {
                log::warn!("looking for computers took over {SEARCH_LIMIT:?}; gave up");
                self.search = Search::Failed;
            }
        }
        self.rearrange(cx);
    }

    fn rearrange(&mut self, cx: &mut Context<Self>) {
        let all = self.saved.iter().chain(&self.computers).cloned().collect();
        self.arranged = network::arrange(all);
        cx.notify();
    }
}
