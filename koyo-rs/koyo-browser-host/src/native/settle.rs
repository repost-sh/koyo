//! Where a page's views go: in the pane's view while a pane draws it in a window seen, parked
//! in its holder while an agent keeps it and no pane draws it, else out of every window, which
//! is what hides it (`docs/native-pages.md` 5).

use std::cell::RefCell;
use std::collections::HashMap;

use koyo_browser_ipc::PaneId;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{COMPOSITOR, Screen, Views, WEB_CONTENTS, find_view, holder, page, reveal, tell_keyboard};

/// A pane's placement remembered when the app places a page before the host has created it.
struct Pending {
    container: Retained<NSView>,
    home: Retained<NSView>,
    size: NSSize,
}

thread_local! {
    /// Placements received ahead of [`super::create`], consumed as soon as the page is created.
    static PENDING: RefCell<HashMap<PaneId, Pending>> = RefCell::new(HashMap::new());
}

/// Remembers `pane`'s placement until [`super::create`] inserts its entry.
fn remember(pane: PaneId, container: &NSView, home: &NSView, size: NSSize) {
    PENDING.with(|pending| {
        pending.borrow_mut().insert(
            pane,
            Pending {
                container: Retained::from(container),
                home: Retained::from(home),
                size,
            },
        );
    });
}

/// Takes any placement remembered for `pane` before it was created.
pub(super) fn take_pending(
    pane: PaneId,
) -> (Option<Retained<NSView>>, Option<Retained<NSView>>, Option<NSSize>) {
    match PENDING.with(|pending| pending.borrow_mut().remove(&pane)) {
        Some(pending) => (Some(pending.container), Some(pending.home), Some(pending.size)),
        None => (None, None, None),
    }
}

/// Drops a pending placement if `container` still owns it.
pub(super) fn release_pending(pane: PaneId, container: &NSView) {
    PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        let owned = pending
            .get(&pane)
            .is_some_and(|entry| std::ptr::eq(&raw const *entry.container, container));
        if owned {
            pending.remove(&pane);
        }
    });
}

/// Drops any pending placement for `pane`.
pub(super) fn forget_pending(pane: PaneId) {
    PENDING.with(|pending| {
        pending.borrow_mut().remove(&pane);
    });
}

/// Drops all pending placements as the host stops.
pub(super) fn clear_pending() {
    PENDING.with(|pending| pending.borrow_mut().clear());
}

/// Shows `pane`'s page in `container`, a view of the app's, which the page's views fill, and
/// puts its holder over `screen`, where the container is on screen (in points from the bottom
/// left): the page is that size. Whole points, both: Chromium lays the page out by its
/// holder's size, a window's, and the views resize with the container, so the two have to
/// agree, and a view between points puts Chromium's picture off it (`docs/native-pages.md`
/// 6). `home` is the app's own view in that window, which takes the keys the page leaves.
/// The app calls this as it draws the pane, each time.
pub fn place(pane: PaneId, container: &NSView, home: &NSView, screen: NSRect) {
    let Some((moved, holder)) = page(pane, |entry| {
        let same = entry.shown_by(container);
        if !same {
            entry.shown_in = Some(Retained::from(container));
            entry.withdrawn = false;
            entry.home = Some(Retained::from(home));
        }
        entry.size = screen.size;
        let moved = !same || entry.views.is_none();
        (moved, entry.holder.as_ref().map(|(_, holder)| holder.clone()))
    }) else {
        remember(pane, container, home, screen.size);
        return;
    };
    if moved {
        settle(pane);
    }
    let Some(holder) = holder else {
        return;
    };
    debug_assert!(
        screen.size.width.fract() == 0. && screen.size.height.fract() == 0.,
        "a native page between points: {} by {}",
        screen.size.width,
        screen.size.height
    );
    if holder.frame() != screen {
        holder.setFrame_display(screen, false);
    }
}

/// Puts a holder of `size` where it is while no pane shows its page: all but a point of it
/// past the screen's bottom left corner, where it still counts as on screen.
pub(super) fn park(holder: &NSWindow, size: NSSize) {
    let parked = NSRect::new(NSPoint::new(1. - size.width, 1. - size.height), size);
    if holder.frame() != parked {
        holder.setFrame_display(parked, false);
    }
}

/// Where a page's views go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// In the app's view of the pane that draws the page: it's on screen for the engine.
    Pane,
    /// Parked in its holder off the screen, no pane drawing it: on screen for the engine all
    /// the same.
    Holder,
    /// Out of every window: hidden.
    Nowhere,
}

/// What the app says of a page's sight: whether an agent keeps it on screen for the engine,
/// and whether the window its pane draws it in counts as seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sight {
    pub(super) kept: bool,
    pub(super) seen: bool,
}

/// Where the views of a page go that a pane draws or not (`drawn`), by what the app says of
/// its sight. The page is on screen for the engine while a pane draws it in a window seen, or
/// while it's kept.
pub(super) fn spot(drawn: bool, sight: Sight) -> Spot {
    match (drawn, sight.kept || sight.seen) {
        (true, true) => Spot::Pane,
        (false, true) if sight.kept => Spot::Holder,
        _ => Spot::Nowhere,
    }
}

/// Puts `pane`'s views where they belong now. The page is on screen for the engine while a
/// pane draws it in a window seen, or while an agent keeps it ([`sight`]): in the app's view
/// if a pane draws it, else parked in the holder off the screen. Else out of every window,
/// which is what hides it: Chromium is told not to judge by what covers a window (`app.rs`),
/// so a parked page is awake whatever is in front. The holder stays shown either way
/// (`docs/native-pages.md` 5); the windows Chromium ties to it go where the views are
/// ([`holder::rehome`]). Where a pane draws the page is the host's to know as the pane does
/// ([`place`], [`release`]): a page a pane stops drawing that no agent keeps leaves every
/// window at once, and is hidden once, not parked and woken first. A page that goes into a pane
/// before a frame of it is on screen since the engine showed it shows nothing there until one
/// is ([`super::presented`]), and one whose pane's view is letting go of it shows nothing there
/// either ([`super::withdraw`]). A page leaving a window the person sees leaves the screen
/// before Chromium is told it's hidden ([`reveal::vanish`]).
pub(super) fn settle(pane: PaneId) {
    let settled = page(pane, |entry| {
        let spot = spot(entry.shown_in.is_some(), entry.sight);
        let on_screen = spot != Spot::Nowhere;
        let changed = (entry.screen != Screen::Off) != on_screen;
        if changed {
            entry.screen = if on_screen { Screen::Shown } else { Screen::Off };
        }
        let made = (entry.holder.clone()).map(|(_, holder)| (holder, entry.views.clone(), entry.shown_in.clone(), entry.size));
        (changed, spot, entry.lit(), made)
    });
    let Some((changed, spot, lit, made)) = settled else {
        return;
    };
    if changed {
        crate::sight::shown(pane, spot != Spot::Nowhere);
    }
    let Some((holder, known, shown_in, size)) = made else {
        return;
    };
    let made = || {
        let content = holder.contentView()?;
        Some((find_view(&content, COMPOSITOR)?, find_view(&content, WEB_CONTENTS)?))
    };
    let Some((compositor, web)) = known.clone().or_else(made) else {
        return;
    };
    if known.is_none() {
        page(pane, |entry| entry.views = Some((compositor.clone(), web.clone())));
        // SAFETY: both are live views, on the main thread.
        unsafe {
            koyo_seam::pages::register(
                pane,
                Retained::as_ptr(&compositor).cast_mut().cast(),
                Retained::as_ptr(&web).cast_mut().cast(),
            );
        }
    }
    let into = |parent: &NSView| {
        let bounds = parent.bounds();
        for view in [&compositor, &web] {
            if !view.isDescendantOf(parent) {
                parent.addSubview(view);
                view.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
            }
            if view.frame() != bounds {
                view.setFrame(bounds);
            }
        }
    };
    let to = match spot {
        Spot::Pane => shown_in.clone(),
        Spot::Holder => holder.contentView(),
        Spot::Nowhere => None,
    };
    let to_window = to.as_ref().and_then(|parent| parent.window());
    let leaving = web.window().is_some_and(|now| {
        (to_window.as_ref()).is_none_or(|to| !std::ptr::eq(&raw const *now, &raw const **to))
    });
    if leaving {
        tell_keyboard(pane, Views::Leaving);
    }
    let arriving = to_window.is_some();
    let apps = |window: &&NSWindow| !std::ptr::eq(std::ptr::from_ref(*window), &raw const *holder);
    let from_window = web.window();
    let from_app = from_window.as_deref().filter(apps);
    if leaving && from_app.is_some() {
        reveal::vanish([&compositor, &web]);
    }
    if let Some(parent) = to {
        into(&parent);
    } else {
        compositor.removeFromSuperview();
        web.removeFromSuperview();
    }
    if spot == Spot::Pane {
        if lit {
            reveal::reveal([&compositor, &web], false);
        } else {
            reveal::hide([&compositor, &web]);
        }
    }
    if shown_in.is_none() {
        park(&holder, size);
    }
    holder::rehome(&holder, from_app, to_window.as_deref().filter(apps));
    if arriving {
        tell_keyboard(pane, Views::Arrived);
    }
}
