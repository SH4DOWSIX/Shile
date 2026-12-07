//! What the settings page is made of: a [`Group`] is a heading over a card, an [`Item`] is a row of
//! that card. Categories build them ([`super::categories`]), [`super::cards`] draws them, and
//! [`super::finding`] searches them.
//!
//! An item can say how to put it back ([`Reset`]): while it differs from how it started it shows an
//! arrow, its category a dot, and the page "Reset this page".

use std::rc::Rc;

use gpui::{Action, AnyElement, App, IntoElement, SharedString, Window};

use crate::shortcut_list::{self, Keys};

/// A heading and the card under it.
pub struct Group {
    pub title: SharedString,
    pub items: Vec<Item>,
    /// For what belongs to the whole card (its rows' order); its arrow is beside the heading.
    pub reset: Option<Reset>,
}

impl Group {
    pub fn new(title: impl Into<SharedString>, items: Vec<Item>) -> Self {
        Self {
            title: title.into(),
            items,
            reset: None,
        }
    }

    pub fn reset(mut self, reset: Reset) -> Self {
        self.reset = Some(reset);
        self
    }

    /// The ways to put back everything in the card that was changed.
    pub fn changed<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = &'a Reset> {
        self.items
            .iter()
            .filter_map(|item| item.reset.as_ref())
            .chain(self.reset.as_ref())
            .filter(move |reset| (reset.changed)(cx))
    }
}

/// How to tell that something was changed, and how to put it back.
#[derive(Clone)]
pub struct Reset {
    pub changed: Rc<dyn Fn(&App) -> bool>,
    pub put_back: Rc<dyn Fn(&mut App)>,
    /// Whether it gets an arrow (not when the row already has a button that does the same).
    pub arrow: bool,
}

impl Reset {
    pub fn new(
        changed: impl Fn(&App) -> bool + 'static,
        put_back: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self {
            changed: Rc::new(changed),
            put_back: Rc::new(put_back),
            arrow: true,
        }
    }

    pub fn without_arrow(mut self) -> Self {
        self.arrow = false;
        self
    }
}

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// One row of a card: its name and a line about it at the left, its control at the right.
pub struct Item {
    pub title: SharedString,
    pub about: SharedString,
    /// Extra words the search finds it by.
    pub keywords: String,
    /// The shortcuts shown as chips after the name.
    pub keys: Vec<Keys>,
    /// Drawn before the name (a workspace's icon).
    pub lead: Option<Draw>,
    /// Drawn in place of the name (a workspace being renamed).
    pub name: Option<Draw>,
    /// At the right.
    pub control: Option<Draw>,
    /// Under the name, over the row's whole width.
    pub below: Option<Draw>,
    pub reset: Option<Reset>,
}

fn draw<E: IntoElement>(f: impl Fn(&mut Window, &mut App) -> E + 'static) -> Option<Draw> {
    Some(Box::new(move |window, cx| f(window, cx).into_any_element()))
}

impl Item {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            about: SharedString::default(),
            keywords: String::new(),
            keys: Vec::new(),
            lead: None,
            name: None,
            control: None,
            below: None,
            reset: None,
        }
    }

    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = about.into();
        self
    }

    pub fn keywords(mut self, words: &[&str]) -> Self {
        self.keywords = words.join(" ");
        self
    }

    /// Shows the shortcut of `action` (read from the keymap, so it's always the one that works).
    pub fn key(mut self, action: impl Action) -> Self {
        self.keys.push(Keys::Of(Box::new(action)));
        self
    }

    pub fn lead<E: IntoElement>(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.lead = draw(f);
        self
    }

    pub fn name<E: IntoElement>(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.name = draw(f);
        self
    }

    pub fn control<E: IntoElement>(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.control = draw(f);
        self
    }

    pub fn below<E: IntoElement>(
        mut self,
        f: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.below = draw(f);
        self
    }

    pub fn reset(mut self, reset: Reset) -> Self {
        self.reset = Some(reset);
        self
    }

    /// The familiar key of each of its shortcuts, as things are bound now.
    pub fn written_keys(&self, cx: &App) -> Vec<String> {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        self.keys
            .iter()
            .filter_map(|keys| shortcut_list::row_keys(&keymap, keys).into_iter().next())
            .collect()
    }
}
