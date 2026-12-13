//! A page full screen, as a video's button puts it (`requestFullscreen`). Chromium fills the
//! page's own view with the element; the app then gives the page the screen: the window goes
//! full screen, unless it is already, and shows that page alone, until the page leaves full
//! screen, closes, the person presses Escape, or takes the window out of full screen. With
//! Browser › "Full screen fills the screen" off, the page stays in its pane, as Chromium leaves
//! it.
//!
//! The page says where its full screen is; the shell of the window drawing the page keeps what
//! the app did with that window for it ([`settle`]), so the window comes out of full screen
//! however the page left it. Another window, drawing other tabs, goes on as it was.

use gpui_kit::{AnyWindowHandle, App, Context, Entity, Global, WeakEntity, Window};
use koyo_browser_ipc::AppRequest;

use super::view::BrowserView;
use crate::settings;

/// Where a page's full screen is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Fullscreen {
    #[default]
    Off,
    /// In its pane, the window as it was.
    Pane,
    /// On the whole screen, which the window shows it alone on.
    Screen,
}

/// The page on the whole screen, and what the app did with the window for it.
#[derive(Default)]
enum OnScreen {
    #[default]
    None,
    /// A page went full screen: the window drawing it goes full screen as its shell next draws
    /// it.
    Asked(WeakEntity<BrowserView>),
    /// `window` shows the page alone, full screen.
    Shown {
        page: WeakEntity<BrowserView>,
        window: AnyWindowHandle,
        /// Whether the app put the window in full screen for it, so takes it out again.
        took: bool,
        /// Whether the window has been seen full screen since: from then on, the window out of
        /// full screen means the person took it out.
        seen: bool,
    },
}

impl Global for OnScreen {}

/// `page`, while it's alive and full screen on the whole screen.
fn filling(page: &WeakEntity<BrowserView>, cx: &App) -> Option<Entity<BrowserView>> {
    (page.upgrade()).filter(|page| page.read(cx).fullscreen == Fullscreen::Screen)
}

/// Whether a window holds a page, its tab: the one the window it asks of shows.
pub type Holds<'a> = &'a dyn Fn(&Entity<BrowserView>, &App) -> bool;

/// The page asking for the whole screen, or filling it, of `window`, which `holds` the pages it
/// holds: one it holds asking, or the one it showed alone. A page gone as it asked is any
/// window's, for the first to settle.
fn of_window(
    on_screen: &OnScreen,
    (window, holds): (AnyWindowHandle, Holds),
    cx: &App,
) -> Option<WeakEntity<BrowserView>> {
    match on_screen {
        OnScreen::Asked(page) => match page.upgrade() {
            Some(asking) => holds(&asking, cx).then(|| page.clone()),
            None => Some(page.clone()),
        },
        OnScreen::Shown {
            page,
            window: shown,
            ..
        } => (*shown == window).then(|| page.clone()),
        OnScreen::None => None,
    }
}

/// Whether a page fills `window` full screen, which then shows it alone ([`settle`]), as `holds`
/// says which pages are the window's. Read as `settle` reads it, untracked, so a view that asks as
/// it's drawn isn't drawn again for it.
pub fn fills_window(window: &Window, holds: Holds, cx: &mut App) -> bool {
    let on_screen = std::mem::take(cx.default_global::<OnScreen>());
    let page = of_window(&on_screen, (window.window_handle(), holds), cx);
    *cx.default_global::<OnScreen>() = on_screen;
    page.is_some_and(|page| filling(&page, cx).is_some())
}

/// The page full screen on the whole screen in `window`, if one is, which the window then shows
/// alone, as its shell draws it: the window goes full screen for the page as it starts, focused on
/// it, and comes out once the page has left, closed or not, if the app put it in. What another
/// window's page asks is that window's to settle; `holds` says which pages are this window's.
pub fn settle(window: &mut Window, holds: Holds, cx: &mut App) -> Option<Entity<BrowserView>> {
    let on_screen = std::mem::take(cx.default_global::<OnScreen>());
    if of_window(&on_screen, (window.window_handle(), holds), cx).is_none() {
        *cx.default_global::<OnScreen>() = on_screen;
        return None;
    }
    let (now, page) = match on_screen {
        OnScreen::None => (OnScreen::None, None),
        OnScreen::Asked(asked) => match filling(&asked, cx) {
            Some(page) => {
                let took = !window.is_fullscreen();
                if took {
                    window.toggle_fullscreen();
                }
                let focus = page.read(cx).focus.clone();
                window.focus(&focus, cx);
                let seen = !took;
                (
                    OnScreen::Shown {
                        page: asked,
                        window: window.window_handle(),
                        took,
                        seen,
                    },
                    Some(page),
                )
            }
            None => (OnScreen::None, None),
        },
        OnScreen::Shown {
            page,
            window: shown_in,
            took,
            seen,
        } => {
            if let Some(shown) = filling(&page, cx) {
                let window = shown_in;
                (
                    OnScreen::Shown {
                        page,
                        window,
                        took,
                        seen,
                    },
                    Some(shown),
                )
            } else {
                if took && window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
                (OnScreen::None, None)
            }
        }
    };
    cx.set_global(now);
    page
}

/// `window` changed size: once it was full screen for the page it shows alone, it out of full
/// screen means the person took it out, and the page leaves full screen too.
pub fn window_resized(window: &mut Window, cx: &mut App) {
    let (full, resized) = (window.is_fullscreen(), window.window_handle());
    let OnScreen::Shown {
        page, window, seen, ..
    } = cx.default_global::<OnScreen>()
    else {
        return;
    };
    if *window != resized {
        return;
    }
    if full {
        *seen = true;
        return;
    }
    if !std::mem::take(seen) {
        return;
    }
    if let Some(page) = page.upgrade() {
        page.update(cx, BrowserView::exit_fullscreen);
    }
}

impl BrowserView {
    /// The page went full screen (`on`) or left it.
    pub(super) fn fullscreen_changed(&mut self, on: bool, cx: &mut Context<Self>) {
        self.fullscreen = if !on {
            Fullscreen::Off
        } else if settings::get(cx).fullscreen_fills_screen {
            let me = cx.entity().downgrade();
            cx.set_global(OnScreen::Asked(me));
            Fullscreen::Screen
        } else {
            Fullscreen::Pane
        };
        cx.notify();
        #[expect(
            clippy::disallowed_methods,
            reason = "the shell settles the window's full screen as it draws, reading where a page's is untracked"
        )]
        cx.refresh_windows();
    }

    /// Has the page leave full screen, if it's in it: whether it was. It says so as it does
    /// (`fullscreen_changed`).
    pub(super) fn exit_fullscreen(&mut self, cx: &mut Context<Self>) -> bool {
        let on = self.is_fullscreen();
        if on {
            let pane = self.pane;
            self.send_to_page(AppRequest::ExitFullscreen { pane }, cx);
        }
        on
    }

    /// Whether the page is full screen, in its pane or on the whole screen.
    pub(super) fn is_fullscreen(&self) -> bool {
        self.fullscreen != Fullscreen::Off
    }

    /// Whether the page is full screen on the whole screen, which it then fills alone.
    pub(super) fn fills_screen(&self) -> bool {
        self.fullscreen == Fullscreen::Screen
    }
}
