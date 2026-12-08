//! The setting that starts Shile as the user signs in, with no window (the quiet index, task 5). Off
//! until the user turns it on; a portable Shile doesn't offer it.
//!
//! **Nothing about it is in Shile's settings**: the shortcut in Windows' Startup folder
//! ([`shile_platform::start_with_windows`]) is the setting, so the switch says how things are. It's
//! looked at when the settings page opens and whenever its window comes to the front, since Windows'
//! own settings can turn it off too.
//!
//! It needs "Keep running in the background" ([`crate::background`]): turning this on turns that on, and
//! turning that off turns this off. A Shile started this way without it ends at once (`main`), so
//! the switch shows as off then.
//!
//! The disk is only touched on a background thread, one step at a time.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, Global};
use shile_core::FsError;
use shile_core::data_folder;
use shile_platform::start_with_windows::{self as shortcut, State, Trouble};

use crate::strings::start_with_windows as text;
use crate::{background, settings, windows};

/// What to do with the shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Look,
    Turn(bool),
}

/// What was last seen, and what's being done.
#[derive(Default)]
pub struct StartWithWindows {
    state: State,
    working: bool,
    /// Asked for meanwhile.
    next: Option<Step>,
}

struct GlobalStart(Entity<StartWithWindows>);

impl Global for GlobalStart {}

pub fn init(cx: &mut App) {
    let start = cx.new(|_| StartWithWindows::default());
    cx.set_global(GlobalStart(start));
}

pub fn global(cx: &App) -> Entity<StartWithWindows> {
    cx.global::<GlobalStart>().0.clone()
}

/// Whether this Shile can be started with Windows. A portable one may be on a stick that isn't
/// there, and has no uninstaller to take the shortcut away.
pub fn is_offered() -> bool {
    !data_folder::is_portable()
}

/// Whether Shile starts with Windows, as last seen.
pub fn is_on(cx: &App) -> bool {
    background::is_on(cx) && global(cx).read(cx).state == State::On
}

/// Looks again whether it does.
pub fn look_again(cx: &mut App) {
    if is_offered() {
        global(cx).update(cx, |start, cx| start.ask(Step::Look, cx));
    }
}

/// Has Shile start with Windows (`on`) or not. Says so if that can't be done.
pub fn set(on: bool, cx: &mut App) {
    if is_offered() {
        global(cx).update(cx, |start, cx| start.ask(Step::Turn(on), cx));
    }
}

/// Takes the shortcut away: this program is about to be uninstalled ([`crate::uninstall`]).
pub fn take_back() -> Result<(), Trouble> {
    shortcut::turn_off(&program()?)
}

fn program() -> Result<PathBuf, Trouble> {
    std::env::current_exe().map_err(|e| Trouble::Disk(FsError::from(e)))
}

fn run(step: Step) -> Result<State, Trouble> {
    let program = program()?;
    match step {
        Step::Look => Ok(shortcut::state(&program)),
        Step::Turn(true) => shortcut::turn_on(&program),
        Step::Turn(false) => shortcut::turn_off(&program).map(|()| State::Off),
    }
}

impl StartWithWindows {
    fn ask(&mut self, step: Step, cx: &mut Context<Self>) {
        if self.working {
            self.next = after(self.next, step);
            return;
        }
        self.working = true;
        let working = cx.background_spawn(async move { run(step) });
        cx.spawn(async move |this, cx| {
            let result = working.await;
            let done = this.update(cx, |this, cx| this.done(step, result, cx));
            if done.is_err() {
                log::debug!("Shile closed before it knew whether it starts with Windows");
            }
        })
        .detach();
    }

    fn done(&mut self, step: Step, result: Result<State, Trouble>, cx: &mut Context<Self>) {
        self.working = false;
        let next = self.next.take();
        match result {
            Ok(state) => {
                self.state = state;
                cx.notify();
                // Unless the user has changed their mind meanwhile.
                if step == Step::Turn(true) && next != Some(Step::Turn(false)) {
                    settings::update(cx, |s| s.keep_running = true);
                    if state == State::OffInWindows {
                        tell(text::OFF_IN_WINDOWS_TITLE, text::OFF_IN_WINDOWS.into(), cx);
                    }
                }
            }
            Err(why) => {
                log::error!("start with Windows: {step:?} failed: {why}");
                if let Step::Turn(on) = step {
                    tell(text::COULDNT_TITLE, text::couldnt(on, &why), cx);
                }
            }
        }
        if let Some(next) = next {
            self.ask(next, cx);
        }
    }
}

/// What's left to do when `step` is asked for while `waiting` is: the last wish counts, and only
/// looking never takes its place.
fn after(waiting: Option<Step>, step: Step) -> Option<Step> {
    match (waiting, step) {
        (Some(Step::Turn(on)), Step::Look) => Some(Step::Turn(on)),
        _ => Some(step),
    }
}

/// Says it in the window used last, once the update going on is over (it may be that window's).
fn tell(title: &'static str, message: String, cx: &mut App) {
    cx.defer(move |cx| windows::warn(title, message.into(), cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_wish_counts() {
        let (on, off) = (Step::Turn(true), Step::Turn(false));
        assert_eq!(after(None, Step::Look), Some(Step::Look));
        assert_eq!(after(Some(Step::Look), on), Some(on));
        assert_eq!(after(Some(on), off), Some(off));
        assert_eq!(after(Some(off), Step::Look), Some(off));
    }
}
