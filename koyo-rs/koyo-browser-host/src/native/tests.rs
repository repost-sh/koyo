//! A page's views moving, as the app's keyboard hears of it, and what its browser tells
//! Chromium of it. A page says a frame of it is on screen once each time it's shown.

use std::cell::Cell;

use objc2_foundation::NSSize;

use super::parts::mark;
use super::settle::{Sight, Spot, settle, spot};
use super::{Entry, PAGES, PaneId, Screen, Views, closed, page, painted, presented};

thread_local! {
    /// What the keyboard last heard: the page, how its views move, and whether the page was
    /// still known then.
    static HEARD: Cell<Option<(PaneId, Views, bool)>> = const { Cell::new(None) };
}

/// What the host tells the layer's keyboard, noted as it's told.
pub(super) fn heard(pane: PaneId, views: Views) {
    HEARD.set(Some((pane, views, page(pane, |_| ()).is_some())));
}

/// A page with none of its views made, as it is before CEF makes them.
pub(crate) fn opened(pane: PaneId) {
    let entry = Entry {
        holder: None,
        views: None,
        shown_in: None,
        withdrawn: false,
        home: None,
        sight: Sight { kept: true, seen: true },
        screen: Screen::Shown,
        painted: false,
        size: NSSize::new(800., 600.),
        base: super::PAGE_BASE,
    };
    PAGES.with(|pages| pages.borrow_mut().insert(pane, entry));
}

#[test]
fn a_page_closing_tells_the_keyboard_while_the_page_is_still_there() {
    opened(7);
    closed(7);
    assert_eq!(HEARD.get(), Some((7, Views::Leaving, true)));
    assert!(page(7, |_| ()).is_none(), "and then it's gone");
    HEARD.set(None);
    closed(7);
    assert_eq!(HEARD.get(), None, "a page closed already tells nothing");
}

/// A page a pane stops drawing that no agent keeps leaves every window at once: it isn't
/// parked in its holder first, which woke it and hid it again as a tab was left.
#[test]
fn a_page_no_pane_draws_and_no_agent_keeps_is_in_no_window() {
    assert_eq!(spot(false, Sight { kept: false, seen: true }), Spot::Nowhere, "a tab the person left");
    assert_eq!(spot(false, Sight { kept: true, seen: true }), Spot::Holder, "a page an agent uses out of sight");
    assert_eq!(spot(true, Sight { kept: false, seen: true }), Spot::Pane, "a tab the person sees");
    assert_eq!(spot(true, Sight { kept: false, seen: false }), Spot::Nowhere, "its window covered or minimized");
    assert_eq!(spot(true, Sight { kept: true, seen: false }), Spot::Pane, "an agent uses it, its window unseen");
}

/// Chromium's word that a frame of a page is on screen is news once a showing: the app is told
/// once, and again only after the page was hidden and shown again.
#[test]
fn a_frame_of_a_page_on_screen_is_news_once_each_time_it_is_shown() {
    let kept = |kept| {
        page(8, |entry| entry.sight.kept = kept);
        settle(8);
    };
    opened(8);
    assert!(!painted(8), "a page that paints before the engine says a frame of it is on screen");
    assert!(presented(8), "the first frame of a page opened");
    assert!(!presented(8), "said again of the same showing");
    kept(true);
    assert!(!presented(8), "said again as nothing hid it");
    kept(false);
    assert!(!presented(8), "said of a page hidden");
    kept(true);
    assert!(presented(8), "the first frame since it was shown again");
    closed(8);
}

/// A page shown as it starts loading has no document to draw, and the first frame Chromium
/// presents of it is the engine's white: it isn't said to be on screen, and its view shows
/// nothing, until it has painted.
#[test]
fn a_page_that_has_painted_nothing_is_not_on_screen_until_it_paints() {
    opened(9);
    assert!(!presented(9), "the engine's frame of a page with nothing to draw yet");
    assert!(painted(9), "its first paint, which is on screen by then");
    assert!(!painted(9), "its next document's first paint");
    assert!(!presented(9), "said again of the same showing");
    closed(9);

    opened(9);
    assert!(!presented(9));
    page(9, |entry| entry.sight.kept = false);
    settle(9);
    assert!(!painted(9), "a page hidden before it painted");
    page(9, |entry| entry.sight.kept = true);
    settle(9);
    assert!(presented(9), "shown again, having painted");
    closed(9);
}

/// Chromium keeps the extensions' actions, popups and shortcuts of a browser marked for them
/// only: a page's, while the host talks to the engine about extensions. An extension's
/// shortcut in a `DevTools` pane would run its action with the frontend for its tab, and one
/// with no pipe would run where the app shows nothing of it.
#[test]
fn only_a_page_is_marked_for_its_extensions_and_only_with_the_pipe_open() {
    assert_eq!(mark(false, true), Some("koyo_extensions"), "a page, the pipe open");
    assert_eq!(mark(true, true), None, "a DevTools pane or window, the pipe open");
    assert_eq!(mark(false, false), None, "a page, no pipe to the engine");
    assert_eq!(mark(true, false), None, "a DevTools pane, no pipe to the engine");
}
