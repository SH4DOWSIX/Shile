//! The places files can be dropped on, and which one is under the mouse.
//!
//! Every place that takes drops (a folder row, the list's empty space, a tree folder, a
//! favorite, a drive, a tab) wraps its element with [`zone`]. While files are dragged over a
//! window, [`super::incoming`] passes each mouse position to GPUI, and every zone the mouse is
//! really over **claims** it ([`Claim`]). "Really over" is GPUI's own hit test, so a row
//! scrolled out of sight or covered by something (a card in the corner) never claims it. The
//! deepest claim wins (a folder row inside the list beats the list itself), whatever order GPUI
//! asks them in. The winner is what a drop there would land in, and it's drawn highlighted
//! ([`is_hovered`], [`outline`]).
//!
//! Zone ids must be unique across **all** windows (the highlight is app-wide): build them from
//! something each window has its own of (a view, a tab, the window's sidebar tree).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, ElementId, Global, Hitbox, HitboxBehavior, InteractiveElement,
    IntoElement, ParentElement as _, Pixels, Point, SharedString, Stateful, Styled as _,
    WeakEntity, canvas, div,
};
use shile_ui::ActiveColors as _;

use crate::explorer::ExplorerView;

/// How deep a zone sits: a deeper one wins over one it lies inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Depth {
    /// A whole area (the file list's empty space).
    Area,
    /// One item in it (a folder row, a tab, a sidebar row).
    Item,
}

/// What a drop in a zone does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The items are copied, moved (or, later, linked) into `folder`; `name` is how the caption
    /// names it ("Move to `name`").
    Into { folder: PathBuf, name: SharedString },
    /// The dragged folders become favorites at this position (`None`: at the end).
    Favorite { at: Option<usize> },
    /// The items are gathered in the collection tray (nothing happens to them).
    Tray,
}

/// A place files can be dropped on.
#[derive(Clone)]
pub struct Zone {
    /// Unique within its window: what [`is_hovered`] compares.
    pub id: ElementId,
    pub target: Target,
    pub depth: Depth,
    /// The folder view showing `target`'s folder, if the zone is that view's own list: it selects
    /// what lands.
    pub view: Option<WeakEntity<ExplorerView>>,
    /// What resting a drag on the zone for a moment does (a tab switches to itself), if
    /// anything ([`super::resting`]).
    pub on_rest: Option<OnRest>,
}

/// What resting a drag on a zone does.
pub type OnRest = Rc<dyn Fn(&mut gpui::Window, &mut App)>;

impl Zone {
    /// A zone dropping into `folder`.
    pub fn into(
        id: impl Into<ElementId>,
        folder: PathBuf,
        name: impl Into<SharedString>,
        depth: Depth,
    ) -> Self {
        Self {
            id: id.into(),
            target: Target::Into {
                folder,
                name: name.into(),
            },
            depth,
            view: None,
            on_rest: None,
        }
    }
}

/// The zone under the mouse, for the mouse position it was claimed at.
#[derive(Default)]
pub(super) struct Claim {
    at: Option<Point<Pixels>>,
    zone: Option<Zone>,
    /// The zone drawn highlighted (the last winner shown).
    shown: Option<ElementId>,
}

impl Global for Claim {}

impl Claim {
    /// Forgets the winner, before the mouse position `at` is passed to the zones.
    pub(super) fn start(at: Point<Pixels>, cx: &mut App) {
        let claim = cx.default_global::<Self>();
        claim.at = Some(at);
        claim.zone = None;
    }

    /// The zone that won the last position, if any did.
    pub(super) fn winner(cx: &App) -> Option<Zone> {
        cx.try_global::<Self>().and_then(|c| c.zone.clone())
    }

    /// Makes `zone` the highlighted one (`None`: none). Whether that changed what's drawn.
    pub(super) fn show(zone: Option<&ElementId>, cx: &mut App) -> bool {
        let claim = cx.default_global::<Self>();
        let changed = claim.shown.as_ref() != zone;
        claim.shown = zone.cloned();
        changed
    }

    /// Forgets everything (the drag left or was dropped).
    pub(super) fn clear(cx: &mut App) {
        cx.set_global(Self::default());
    }

    fn offer(zone: Zone, at: Point<Pixels>, cx: &mut App) {
        let claim = cx.default_global::<Self>();
        if claim.at != Some(at) {
            // A zone answering a position that isn't the one being asked about.
            return;
        }
        if claim.zone.as_ref().is_none_or(|won| zone.depth > won.depth) {
            claim.zone = Some(zone);
        }
    }
}

/// Makes `element` a place files can be dropped on: `make` says what a drop at a mouse position
/// (inside the element's bounds) would do, or `None` for nothing. The element becomes
/// `relative` and gets an invisible child covering it, through which GPUI says whether the
/// mouse is really over it.
pub fn zone(
    element: Stateful<Div>,
    make: impl Fn(Point<Pixels>, Bounds<Pixels>) -> Option<Zone> + 'static,
) -> Stateful<Div> {
    let area: Rc<RefCell<Option<Hitbox>>> = Rc::default();
    let marked = area.clone();
    let sensor = canvas(
        move |bounds, window, _| {
            *marked.borrow_mut() = Some(window.insert_hitbox(bounds, HitboxBehavior::Normal));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0();
    element
        .relative()
        .child(sensor)
        .on_drag_move::<gpui::ExternalPaths>(move |event, window, cx| {
            let at = event.event.position;
            let over = area
                .borrow()
                .as_ref()
                .is_some_and(|hitbox| hitbox.is_hovered_at(at, window));
            if over && let Some(zone) = make(at, event.bounds) {
                Claim::offer(zone, at, cx);
            }
        })
}

/// Whether the zone `id` is the one files would be dropped in now (draw it highlighted).
pub fn is_hovered(id: &ElementId, cx: &App) -> bool {
    cx.try_global::<Claim>()
        .is_some_and(|c| c.shown.as_ref() == Some(id))
}

/// The highlight over a zone files would be dropped in (DESIGN.md "Drag and drop"): a 1 px
/// accent outline and the selection wash, behind the zone's content so nothing in it moves.
/// Give it as the zone's **first** child (later ones are drawn over it); the zone must be
/// `relative`.
pub fn outline(radius: gpui::Rems, cx: &App) -> AnyElement {
    let c = cx.colors();
    div()
        .absolute()
        .inset_0()
        .rounded(radius)
        .border_1()
        .border_color(c.accent)
        .bg(c.selection)
        .into_any_element()
}

/// Where a dropped item would be put in a list: a 2 px accent line along the zone's top (or
/// bottom) edge, laid over it so nothing moves. The zone must be `relative` ([`zone`] makes it
/// so).
pub fn insert_line(bottom: bool, cx: &App) -> AnyElement {
    let line = div()
        .absolute()
        .left_0()
        .right_0()
        .h(gpui::px(2.))
        .bg(cx.colors().accent);
    if bottom {
        line.bottom_0()
    } else {
        line.top_0()
    }
    .into_any_element()
}

/// The highlight for a whole area (the file list): the outline alone, 2 px, no wash, so the
/// rows stay readable.
pub fn area_outline(cx: &App) -> AnyElement {
    let c = cx.colors();
    div()
        .absolute()
        .inset_0()
        .border_2()
        .border_color(c.accent)
        .into_any_element()
}
