//! Running with no window open (the quiet index, task 4; Settings ▸ Start-up, off by default):
//! closing the last window leaves Shile running, with an icon in the system tray, so the whole-PC search
//! list stays current and Shile opens at once. Copies and moves go on too (owner, 2026-12-08).
//!
//! - **The icon** ([`shile_platform::notification_icon`]) is there the whole time the setting is on,
//!   whether or not a window is open. A click opens Shile ([`windows::come_back`]), its menu can
//!   quit it. The first time Shile stays, it says so once.
//! - **With no window**, pictures and other things made for drawing are let go, and once no file work
//!   is going on the whole program is made quiet (low priority, Windows' power-saving mode).
//!   Whatever looks at the PC now and then only for a window waits for one ([`until_window`]).
//!   [`window_opening`] puts it all back.
//! - **Something to tell or ask** with no window open (a copy that failed, a name already taken)
//!   opens the windows again: [`crate::file_ops`] does that, through [`windows::come_back`].
//!
//! Quitting for real (the icon's menu, the palette, an update, signing out) is GPUI's `quit`, the same
//! as closing the last window while the setting is off.

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, Global, QuitMode, Subscription};
use shile_core::ThemePreference;
use shile_platform::menu_colours::MenuColours;
use shile_platform::notification_icon::{Asked, NotificationIcon, Wording};
use shile_platform::{background, shell_menu};

use crate::strings::{self, background as text};
use crate::{
    archives, file_ops, icons, previews, settings, start_with_windows, thumbnails, windows,
};

const WORDING: Wording = Wording {
    name: strings::APP_NAME,
    open: text::OPEN,
    quit: text::QUIT,
    still_running: text::STILL_RUNNING,
    how_to_quit: text::HOW_TO_QUIT,
};

/// The icon, and how quiet Shile is.
struct Background {
    icon: Option<NotificationIcon>,
    /// Where the icon says what the user asked for.
    asked: mpsc::UnboundedSender<Asked>,
    /// No window is open: what's made for drawing was let go.
    windowless: bool,
    /// The whole program is at low priority.
    quiet: bool,
    /// Whoever waits for a window ([`until_window`]).
    waiting: Vec<oneshot::Sender<()>>,
    _watching: Vec<Subscription>,
}

struct GlobalBackground(Entity<Background>);

impl Global for GlobalBackground {}

/// Whether Shile stays when its last window closes.
pub fn is_on(cx: &App) -> bool {
    settings::current(cx).keep_running
}

/// Follows the setting (before the first window opens, after the file operations are set up).
pub fn init(cx: &mut App) {
    let (asked, mut receiver) = mpsc::unbounded();
    let background = cx.new(|cx| {
        let mut watching = vec![settings::observe(cx, Background::follow_settings)];
        watching.extend(file_ops::observe_busy(cx, Background::settle));
        let mut background = Background {
            icon: None,
            asked,
            windowless: false,
            quiet: false,
            waiting: Vec::new(),
            _watching: watching,
        };
        background.follow_settings(cx);
        background
    });
    cx.set_global(GlobalBackground(background.clone()));
    cx.spawn(async move |cx| {
        while let Some(asked) = receiver.next().await {
            cx.update(|cx| match asked {
                Asked::Open => drop(windows::come_back(cx)),
                Asked::Quit => cx.quit(),
            });
        }
    })
    .detach();
    // GPUI waits for this, up to 200 ms.
    cx.on_app_quit(move |cx| {
        let icon = background.update(cx, |background, _| background.icon.take());
        let going = icon.and_then(NotificationIcon::take_away);
        let executor = cx.background_executor().clone();
        async move {
            if let Some(going) = going {
                executor
                    .spawn(async move {
                        if going.join().is_err() {
                            log::error!("the thread of the icon in the system tray panicked");
                        }
                    })
                    .await;
            }
        }
    })
    .detach();
}

/// Turns the setting on or off. Starting with Windows needs it, so that goes off with it.
pub fn set(on: bool, cx: &mut App) {
    settings::update(cx, |s| s.keep_running = on);
    if !on {
        start_with_windows::set(false, cx);
    }
}

/// Shile was started with Windows ([`crate::start_with_windows`]): it runs with no window from the
/// start. Ends it if the setting is off, as nothing would show that it runs.
pub fn start_without_window(cx: &mut App) {
    if !is_on(cx) {
        log::info!("started with Windows, but not to run in the background: ending");
        cx.quit();
        return;
    }
    log::info!("started in the background");
    let background = cx.global::<GlobalBackground>().0.clone();
    background.update(cx, |background, cx| {
        background.windowless = true;
        background.settle(cx);
    });
}

/// Whether Shile runs with no window.
pub fn is_windowless(cx: &App) -> bool {
    cx.global::<GlobalBackground>().0.read(cx).windowless
}

/// The last window closed and Shile stays.
pub fn last_window_closed(cx: &mut App) {
    let background = cx.global::<GlobalBackground>().0.clone();
    // After the update that closed the window, when all that was in it has gone. One may have
    // opened meanwhile.
    cx.defer(move |cx| {
        if !cx.windows().is_empty() {
            return;
        }
        log::info!("no window open: running in the background");
        background.update(cx, |background, cx| {
            background.windowless = true;
            if !settings::current(cx).told_still_running
                && let Some(icon) = &background.icon
            {
                icon.say_still_running();
                settings::update(cx, |s| s.told_still_running = true);
            }
            background.settle(cx);
        });
        icons::IconCache::let_go(cx);
        thumbnails::Thumbnails::let_go(cx);
        previews::Previews::let_go(cx);
        shell_menu::let_spare_go();
    });
}

/// A window is about to open: back to full speed.
pub fn window_opening(cx: &mut App) {
    let background = cx.global::<GlobalBackground>().0.clone();
    background.update(cx, |background, _| {
        if !std::mem::take(&mut background.windowless) {
            return;
        }
        log::info!("a window opens again");
        background.set_quiet(false);
        shell_menu::warm_up();
        for waiting in background.waiting.drain(..) {
            // It may have given up meanwhile.
            if waiting.send(()).is_err() {}
        }
    });
}

/// Waits until a window is open, for work that only serves one. Says whether it had to wait, so
/// what it knows may be old.
pub async fn until_window(cx: &AsyncApp) -> bool {
    let waiting = cx.update(|cx| {
        let background = cx.try_global::<GlobalBackground>()?.0.clone();
        background.update(cx, |background, _| {
            background.windowless.then(|| {
                let (sender, waiting) = oneshot::channel();
                background.waiting.push(sender);
                waiting
            })
        })
    });
    match waiting {
        Some(waiting) => {
            if waiting.await.is_err() {
                log::debug!("Shile closed while something waited for a window");
            }
            true
        }
        None => false,
    }
}

impl Background {
    /// Makes the icon, and what closing the last window does, as the settings say.
    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let on = is_on(cx);
        let colours = match settings::current(cx).theme {
            ThemePreference::System => MenuColours::LikeWindows,
            ThemePreference::Dark => MenuColours::Dark,
            ThemePreference::Light => MenuColours::Light,
        };
        cx.set_quit_mode(if on {
            QuitMode::Explicit
        } else {
            QuitMode::Default
        });
        match &self.icon {
            Some(_) if !on => self.icon = None,
            Some(icon) => icon.set_colours(colours),
            None if on => {
                let asked = self.asked.clone();
                self.icon = NotificationIcon::show(WORDING, colours, move |what| {
                    if asked.unbounded_send(what).is_err() {
                        log::debug!("the icon in the system tray was used as Shile closed");
                    }
                })
                .inspect_err(|e| log::error!("no icon in the system tray: {e}"))
                .ok();
            }
            None => {}
        }
    }

    /// Quiet with no window open and no file work going on; never slow while the user waits for
    /// either.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let idle = self.windowless && !file_ops::is_busy(cx);
        if idle {
            // Remembered "until you close Shile".
            archives::password::forget_all();
        }
        self.set_quiet(idle);
    }

    fn set_quiet(&mut self, quiet: bool) {
        if std::mem::replace(&mut self.quiet, quiet) != quiet {
            background::set_quiet(quiet);
        }
    }
}
