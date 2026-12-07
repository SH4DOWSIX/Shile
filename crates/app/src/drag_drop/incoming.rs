//! Files dragged over a Shile window: answers Windows ([`DropHandler`]) from the zone under the
//! mouse ([`super::zones`]), and hands a drop to [`super::landing`].
//!
//! Each mouse position is passed to GPUI as one of its own "files dragged in" events, so the
//! zones claim it (and GPUI keeps its pointer state right); the winner and the keys held give
//! the effect ([`shile_core::drop_effect`]) and the caption under the drag picture.
//!
//! A drag only Windows' own drop handler can take ([`Carried::ForWindows`]: items a program
//! hands over just for the drop, virtual files, shell items) is offered to folders only, and its
//! drop is passed on to that folder's Windows handler instead of landing here.
//!
//! Windows calls in on the UI thread, inside its drag loop. The app is borrowed only for the
//! length of each answer, and only in the way that fails quietly if it's busy (then the drag is
//! refused), never in the way that would crash.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, ExternalPaths, FileDropEvent, PlatformInput,
    Window, point, px,
};
use shile_core::drop_effect::{self, Effect, Effects, Keys};
use shile_platform::drop_target::{Answer, Caption, Carried, ClientPoint, DropHandler, Dropped};

use super::resting::Resting;
use super::zones::{Claim, Target, Zone};
use crate::strings::drag_drop as text;

/// The handler for one window.
pub(super) struct Incoming {
    window: AnyWindowHandle,
    cx: AsyncApp,
    /// The files the drag carries (set as it comes in).
    sources: RefCell<Vec<PathBuf>>,
    /// The drag is one for Windows' own drop handler ([`Carried::ForWindows`]).
    for_windows: Cell<bool>,
    /// How long the drag has rested on one zone (a tab opens after a moment).
    resting: RefCell<Resting>,
}

impl Incoming {
    pub(super) fn new(window: AnyWindowHandle, cx: AsyncApp) -> Self {
        Self {
            window,
            cx,
            sources: RefCell::new(Vec::new()),
            for_windows: Cell::new(false),
            resting: RefCell::new(Resting::default()),
        }
    }

    /// Passes the mouse position `at` to the window as `event`, then answers from the zone that
    /// claimed it.
    fn ask(
        &self,
        at: ClientPoint,
        keys: Keys,
        allowed: Effects,
        event: impl FnOnce(gpui::Point<gpui::Pixels>) -> FileDropEvent,
    ) -> Answer {
        self.ask_where(at, keys, allowed, event).0
    }

    /// [`Self::ask`], with the zone a drop would land in (only where it would do something).
    fn ask_where(
        &self,
        at: ClientPoint,
        keys: Keys,
        allowed: Effects,
        event: impl FnOnce(gpui::Point<gpui::Pixels>) -> FileDropEvent,
    ) -> (Answer, Option<Zone>) {
        let sources = self.sources.borrow().clone();
        let for_windows = self.for_windows.get();
        if sources.is_empty() && !for_windows {
            return (Answer::REFUSED, None);
        }
        let answered = self.cx.clone().update_window(self.window, |_, window, cx| {
            let position = logical(at, window);
            Claim::start(position, cx);
            window.dispatch_event(PlatformInput::FileDrop(event(position)), cx);
            let zone = Claim::winner(cx);
            // Resting on a zone that opens (a tab) opens it, whether or not it takes the drop.
            let opens = self
                .resting
                .borrow_mut()
                .at(zone.as_ref().map(|z| &z.id), Instant::now());
            if opens && let Some(on_rest) = zone.as_ref().and_then(|z| z.on_rest.clone()) {
                on_rest(window, cx);
                window.refresh();
            }
            let answer = if for_windows {
                answer_for_windows(zone.as_ref(), &sources, keys, allowed)
            } else {
                answer_for(zone.as_ref(), &sources, keys, allowed)
            };
            // Highlight the zone only where a drop would do something.
            let zone = zone.filter(|_| answer.effect != Effect::None);
            if Claim::show(zone.as_ref().map(|z| &z.id), cx) {
                window.refresh();
            }
            (answer, zone)
        });
        answered.unwrap_or((Answer::REFUSED, None))
    }

    /// Ends the drag in the window: GPUI forgets it and nothing stays highlighted.
    fn finish(&self) {
        self.sources.borrow_mut().clear();
        self.for_windows.set(false);
        self.resting.borrow_mut().clear();
        let ended = self.cx.clone().update_window(self.window, |_, window, cx| {
            Claim::clear(cx);
            window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Exited), cx);
            window.refresh();
        });
        if ended.is_err() {
            log::debug!("a drag ended over a window that has closed");
        }
    }
}

impl DropHandler for Incoming {
    fn enter(
        &self,
        carried: Option<Carried>,
        at: ClientPoint,
        keys: Keys,
        allowed: Effects,
    ) -> Answer {
        let files = match carried {
            Some(Carried::Files(files)) => files,
            Some(Carried::ForWindows(files)) => {
                self.for_windows.set(true);
                files
            }
            None => Vec::new(),
        };
        *self.sources.borrow_mut() = files.clone();
        let paths = ExternalPaths(files.into_iter().collect());
        self.ask(at, keys, allowed, move |position| FileDropEvent::Entered {
            position,
            paths,
        })
    }

    fn over(&self, at: ClientPoint, keys: Keys, allowed: Effects) -> Answer {
        self.ask(at, keys, allowed, |position| FileDropEvent::Pending {
            position,
        })
    }

    fn leave(&self) {
        self.finish();
    }

    fn dropped(&self, at: ClientPoint, keys: Keys, allowed: Effects) -> Dropped {
        let sources = self.sources.borrow().clone();
        let for_windows = self.for_windows.get();
        // Asked once more at the very spot it was let go.
        let (answer, zone) = self.ask_where(at, keys, allowed, |position| FileDropEvent::Pending {
            position,
        });
        self.finish();
        let Some(zone) = zone else {
            return Dropped::Done(Effect::None);
        };
        if for_windows {
            return match zone.target {
                Target::Into { folder, .. } => Dropped::PassOn(folder),
                Target::Favorite { .. } | Target::Tray => Dropped::Done(Effect::None),
            };
        }
        let effect = answer.effect;
        // A right-button drop into a folder asks first: what it offers there.
        let menu = match &zone.target {
            Target::Into { folder, .. } if keys.right_button => {
                drop_effect::offer(&sources, folder, keys, allowed)
            }
            _ => None,
        };
        let asks = menu.is_some();
        // After Windows' drag loop is over: a menu or a question may follow.
        let scheduled = self.cx.clone().update_window(self.window, |_, window, cx| {
            let position = logical(at, window);
            window.defer(cx, move |window, cx| match menu {
                Some(offer) => {
                    super::drop_menu::open(zone, sources, &offer, position, window, cx);
                }
                None => super::landing::land(zone, sources, effect, window, cx),
            });
        });
        if scheduled.is_err() {
            log::warn!("files were dropped while Shile was busy; nothing was done");
            return Dropped::Done(Effect::None);
        }
        Dropped::Done(match effect {
            // Shile moves the items itself: a source told "moved" might delete them.
            Effect::Move => Effect::None,
            // Nothing is decided until the menu's answer.
            _ if asks => Effect::None,
            other => other,
        })
    }
}

/// A point in the window's client area (physical pixels) in GPUI's logical pixels.
fn logical(at: ClientPoint, window: &Window) -> gpui::Point<gpui::Pixels> {
    let scale = window.scale_factor().max(0.1);
    point(px(at.x as f32 / scale), px(at.y as f32 / scale))
}

/// What dropping `sources` in `zone` would do, and the caption saying so.
pub(super) fn answer_for(
    zone: Option<&Zone>,
    sources: &[PathBuf],
    keys: Keys,
    allowed: Effects,
) -> Answer {
    let Some(zone) = zone else {
        return Answer::REFUSED;
    };
    match &zone.target {
        Target::Into { folder, name } => {
            // A right-button drag shows what its menu would have in bold (and can be let go
            // wherever the menu has anything to offer).
            let effect = if keys.right_button {
                drop_effect::offer(sources, folder, keys, allowed).map_or(Effect::None, |o| o.usual)
            } else {
                drop_effect::choose(sources, folder, keys, allowed)
            };
            let message = match effect {
                Effect::None => return Answer::REFUSED,
                Effect::Copy => text::COPY_TO,
                Effect::Move => text::MOVE_TO,
                Effect::Link => text::LINK_IN,
            };
            Answer {
                effect,
                caption: Some(Caption {
                    message: message.to_owned(),
                    place: name.to_string(),
                }),
            }
        }
        Target::Favorite { .. } | Target::Tray => {
            // Nothing happens to the items: the pointer shows a link where the source allows it.
            let effect = [Effect::Link, Effect::Copy, Effect::Move]
                .into_iter()
                .find(|e| allowed.allows(*e))
                .unwrap_or(Effect::None);
            Answer {
                effect,
                caption: Some(Caption {
                    message: match zone.target {
                        Target::Tray => crate::strings::tray::DROP,
                        _ => text::ADD_TO_FAVORITES,
                    }
                    .to_owned(),
                    place: String::new(),
                }),
            }
        }
    }
}

/// What dropping a drag for Windows' own drop handler (carrying `sources`, if it has a file list)
/// in `zone` would likely do (Windows decides on the drop), and the caption saying so: folders
/// only.
pub(super) fn answer_for_windows(
    zone: Option<&Zone>,
    sources: &[PathBuf],
    keys: Keys,
    allowed: Effects,
) -> Answer {
    let Some(Target::Into { folder, name }) = zone.map(|z| &z.target) else {
        return Answer::REFUSED;
    };
    let effect = drop_effect::for_windows(sources, folder, keys, allowed);
    let message = match effect {
        Effect::None => return Answer::REFUSED,
        Effect::Copy => text::COPY_TO,
        Effect::Move => text::MOVE_TO,
        Effect::Link => text::LINK_IN,
    };
    Answer {
        effect,
        caption: Some(Caption {
            message: message.to_owned(),
            place: name.to_string(),
        }),
    }
}

/// Lets the handler call into the app: [`AsyncApp`] for the window `window`.
pub(super) fn for_window(window: &Window, cx: &App) -> Incoming {
    Incoming::new(window.window_handle(), cx.to_async())
}

#[cfg(test)]
mod tests {
    use super::super::zones::Depth;
    use super::*;

    fn into(folder: &str) -> Zone {
        Zone::into("zone", PathBuf::from(folder), "Docs", Depth::Item)
    }

    #[test]
    fn captions_name_the_effect_and_the_folder() {
        let sources = [PathBuf::from(r"C:\a\x.txt")];
        let plain = Keys::default();
        let moved = answer_for(Some(&into(r"C:\b")), &sources, plain, Effects::ALL);
        assert_eq!(moved.effect, Effect::Move);
        let caption = moved.caption.expect("caption");
        assert_eq!(caption.message, text::MOVE_TO);
        assert_eq!(caption.place, "Docs");
        let copied = answer_for(Some(&into(r"D:\b")), &sources, plain, Effects::ALL);
        assert_eq!(copied.effect, Effect::Copy);
        assert_eq!(copied.caption.expect("caption").message, text::COPY_TO);
    }

    #[test]
    fn refusals_have_no_caption() {
        let sources = [PathBuf::from(r"C:\a\x.txt")];
        let plain = Keys::default();
        assert_eq!(
            answer_for(None, &sources, plain, Effects::ALL),
            Answer::REFUSED
        );
        // Into the folder it's already in.
        assert_eq!(
            answer_for(Some(&into(r"C:\a")), &sources, plain, Effects::ALL),
            Answer::REFUSED
        );
    }

    #[test]
    fn alt_makes_shortcuts_and_the_right_button_shows_its_menus_bold_item() {
        let sources = [PathBuf::from(r"C:\a\x.txt")];
        let alt = Keys {
            alt: true,
            ..Keys::default()
        };
        let linked = answer_for(Some(&into(r"C:\b")), &sources, alt, Effects::ALL);
        assert_eq!(linked.effect, Effect::Link);
        assert_eq!(linked.caption.expect("caption").message, text::LINK_IN);
        let right = Keys {
            right_button: true,
            ..Keys::default()
        };
        // Into its own folder a left drag does nothing, but the menu still has Copy (in bold).
        let home = answer_for(Some(&into(r"C:\a")), &sources, right, Effects::ALL);
        assert_eq!(home.effect, Effect::Copy);
        let elsewhere = answer_for(Some(&into(r"C:\b")), &sources, right, Effects::ALL);
        assert_eq!(elsewhere.effect, Effect::Move);
    }

    #[test]
    fn drags_for_windows_go_only_into_folders() {
        let plain = Keys::default();
        let answer = answer_for_windows(Some(&into(r"D:\b")), &[], plain, Effects::ALL);
        assert_eq!(answer.effect, Effect::Copy);
        assert_eq!(answer.caption.expect("caption").message, text::COPY_TO);
        let favorite = Zone {
            id: "fav".into(),
            target: Target::Favorite { at: None },
            depth: Depth::Item,
            view: None,
            on_rest: None,
        };
        assert_eq!(
            answer_for_windows(Some(&favorite), &[], plain, Effects::ALL),
            Answer::REFUSED
        );
        assert_eq!(
            answer_for_windows(None, &[], plain, Effects::ALL),
            Answer::REFUSED
        );
    }

    #[test]
    fn favorites_take_folders_without_touching_them() {
        let zone = Zone {
            id: "fav".into(),
            target: Target::Favorite { at: Some(1) },
            depth: Depth::Item,
            view: None,
            on_rest: None,
        };
        let sources = [PathBuf::from(r"C:\a")];
        let answer = answer_for(Some(&zone), &sources, Keys::default(), Effects::ALL);
        assert_eq!(answer.effect, Effect::Link);
        assert_eq!(
            answer.caption.expect("caption").message,
            text::ADD_TO_FAVORITES
        );
    }
}
