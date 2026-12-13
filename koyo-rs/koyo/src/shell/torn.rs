//! Tabs, loose pages, worktrees and projects torn off a window into windows of their own, and back.
//! Dragged out of the sidebar or the top rail of any window holding it, a tab opens in a whole
//! window, its sidebar listing the tab's project, a loose page in one listing it alone, and a
//! worktree or a project with every tab on it; the
//! window it came from goes on listing it, dimmed, as every window it came from in turn does, and
//! shows in its place that it's open in another window, which brings that window in front or it
//! back. A window torn off that holds nothing any more closes, and closing one gives the window it
//! came from back what it held, where it was: nothing in it stops.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Bounds, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Point, Size, Styled as _, Window, WindowBounds, div, point, px,
    relative, size, transparent_black,
};

use super::flight::card;
use super::reorder::{TabHand, key_of};
use super::splits::DraggedPane;
use super::{Shared, Shell};
use crate::model::{Spot, Win, Workspace};
use crate::native::screen;
use crate::theme::Palette;
use arrive::ComingBack;

pub(in crate::shell) use arrive::open_torn;
pub(super) use elsewhere::{open_elsewhere, project_elsewhere, worktree_elsewhere};
pub(super) use held::heard_let_go;

/// How far up and left of where it's let go a tab torn off opens its window, so the pointer
/// lands on the window's title bar, beside its traffic lights.
const UNDER_POINTER: Point<Pixels> = Point {
    x: px(120.),
    y: px(18.),
};

/// The least a window torn off opens at, as the main window's least.
const LEAST: Size<Pixels> = Size {
    width: px(820.),
    height: px(520.),
};

impl Shell {
    /// Tears off what `tear` tears off the workspace, of what this window holds, into a window of
    /// its own, opened where it was let go, `dropped` in this window, on the same screen, growing
    /// out of its card.
    pub(crate) fn tear_off(
        &mut self,
        tear: impl FnOnce(&mut Workspace, Win) -> Option<u64>,
        dropped: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        let torn = self.shared.update(cx, |shared, cx| {
            let torn = tear(&mut shared.workspace, by);
            cx.notify();
            torn
        });
        let Some(number) = torn else {
            return;
        };
        let (bounds, display) = torn_bounds(window, dropped, cx);
        let shared = self.shared.clone();
        let placed = (WindowBounds::Windowed(bounds), display);
        let landing = card::land(cx);
        let landing = arrive::grows_from(window, landing, cx);
        cx.defer(move |cx| open_torn(&shared, number, placed, landing, cx));
    }

    /// Brings the worktree at `(project, branch)`, and every tab on it, back into this window,
    /// which selects it, found by its id once its window has shrunk into its row
    /// ([`Shell::bring_back`]).
    pub(crate) fn restore_worktree(
        &mut self,
        (project, branch): (usize, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = &self.shared.read(cx).workspace;
        let Some(id) = (workspace.unit(project, branch)).map(|unit| unit.id.clone()) else {
            return;
        };
        let closes = (workspace.unit_holder(project, branch).torn())
            .map(|number| (number, self.row_hand.clone(), key_of(&id)));
        let back = move |workspace: &mut Workspace, by: Win| {
            (workspace.unit_of(&id)).is_some_and(|at| workspace.restore_worktree_to(by, at))
        };
        self.bring_back(closes, back, window, cx);
    }

    /// Brings the project at `project`, and every tab on it, back into this window, which shows
    /// it, found by its key once its window has shrunk into its row ([`Shell::bring_back`]).
    pub(crate) fn restore_project(
        &mut self,
        project: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = &self.shared.read(cx).workspace;
        let Some(key) = (workspace.projects.get(project)).map(|held| held.key.clone()) else {
            return;
        };
        let closes = (workspace.project_holder(project).torn())
            .map(|number| (number, self.row_hand.clone(), key_of(&key)));
        let back = move |workspace: &mut Workspace, by: Win| {
            (workspace.project_index(&key))
                .is_some_and(|project| workspace.restore_project_to(by, project))
        };
        self.bring_back(closes, back, window, cx);
    }

    /// Brings the tab at `at` back into this window, which shows it, found by its first pane once
    /// its window, if it held nothing else, has shrunk into its row ([`Shell::bring_back`]).
    pub(crate) fn restore_tab(
        &mut self,
        at: (usize, usize, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = &self.shared.read(cx).workspace;
        let Some(key) = (workspace.unit(at.0, at.1))
            .and_then(|unit| unit.tabs().get(at.2))
            .map(|tab| tab.first().id)
        else {
            return;
        };
        let spot = Spot::Checkout(at.0, at.1, at.2);
        let back = move |workspace: &mut Workspace, by: Win| {
            let found = workspace.find_pane(|pane| pane.id == key);
            found.is_some_and(|(at, _)| workspace.restore_tab_to(by, at))
        };
        self.bring_back_tab((spot, key), back, window, cx);
    }

    /// Brings the loose page known by `key` back into this window, which shows it, found by its
    /// page once its window, if it held nothing else, has shrunk into its row
    /// ([`Shell::bring_back`]).
    pub(crate) fn restore_loose(&mut self, key: u64, window: &Window, cx: &mut Context<Self>) {
        let Some(spot) = self.shared.read(cx).workspace.spot_of(key) else {
            return;
        };
        let back = move |workspace: &mut Workspace, by: Win| workspace.restore_loose_to(by, key);
        self.bring_back_tab((spot, key), back, window, cx);
    }

    /// Brings the tab at `spot`, known by `key`, back into this window as `back` does to the
    /// workspace ([`Shell::bring_back`]): once its window has shrunk into its row, when it held
    /// nothing else.
    fn bring_back_tab(
        &mut self,
        (spot, key): (Spot, u64),
        back: impl FnOnce(&mut Workspace, Win) -> bool + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = &self.shared.read(cx).workspace;
        let closes = (workspace.holder_of(spot).torn())
            .filter(|_| workspace.holds_alone(spot))
            .map(|number| (number, self.tab_hand.clone(), key));
        self.bring_back(closes, back, window, cx);
    }

    /// Brings something back into this window as `back` does to the workspace: once the window
    /// torn off with the number `closes` gives, which holds nothing else and closes with it, has
    /// shrunk into the row known by its key in its hand's lists (`arrive.rs`); else at once. The
    /// window then holding nothing closes (`Shared::close_windows_holding_nothing`).
    fn bring_back(
        &mut self,
        closes: Option<(u64, Rc<TabHand>, u64)>,
        back: impl FnOnce(&mut Workspace, Win) -> bool + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let by = self.win;
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                if back(&mut shared.workspace, by) {
                    cx.notify();
                }
            });
        };
        match closes {
            Some((number, hand, key)) => {
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            None => back(self, cx),
        }
    }

    /// The window torn off is closing: what it held is the window's it came from again.
    pub(super) fn give_back(&self, cx: &mut App) {
        let Some(number) = self.win.torn() else {
            return;
        };
        self.shared.update(cx, |shared, cx| {
            shared.workspace.forget_window(number);
            shared.forget_frame(number);
            cx.notify();
        });
    }
}

impl Shell {
    /// The middle of a pane while something's in hand: a tab or a loose page of the window let go
    /// there opens in a window of its own, which it says while one's over it. A side of the pane
    /// splits it (`splits.rs`).
    pub(super) fn tear_zone(&self, p: Palette, cx: &Context<Self>) -> AnyElement {
        let tab = |held: &dyn std::any::Any, _: &mut Window, _: &mut App| {
            let held = held.downcast_ref::<DraggedPane>();
            held.and_then(DraggedPane::torn_off).is_some()
        };
        let zone = div()
            .id("tear-zone")
            .debug_selector(|| "tear-zone".to_owned())
            .absolute()
            .left(relative(0.25))
            .right(relative(0.25))
            .top(relative(0.25))
            .bottom(relative(0.25))
            .rounded(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(transparent_black())
            .can_drop(tab)
            .drag_over::<DraggedPane>(move |style, held, _, _| match held.torn_off() {
                Some(_) => style
                    .bg(p.accent.opacity(0.12))
                    .border_2()
                    .border_color(p.accent.opacity(0.6))
                    .text_color(p.accent),
                None => style,
            })
            .child("Open in New Window")
            .on_drop(cx.listener(|this, held: &DraggedPane, window, cx| {
                if let Some(tear) = held.torn_off() {
                    let at = window.mouse_position();
                    this.tear_off(|workspace, by| tear.tear_off(workspace, by), at, window, cx);
                }
            }));
        zone.into_any_element()
    }
}

impl Shared {
    /// Closes the windows torn off that hold nothing any more, a moment from now: their last tab
    /// went back to the main window, or was closed.
    pub(super) fn close_windows_holding_nothing(&mut self, cx: &mut Context<Self>) {
        let numbers: Vec<u64> = (self.workspace.torn_windows().iter())
            .map(|torn| torn.number)
            .filter(|number| !self.workspace.holds_any(*number))
            .collect();
        for number in numbers {
            self.close_torn(number, cx);
        }
    }

    /// Closes the window torn off with `number`, a moment from now, what it held the main
    /// window's again.
    fn close_torn(&mut self, number: u64, cx: &mut Context<Self>) {
        self.workspace.forget_window(number);
        self.forget_frame(number);
        if let Some((handle, _)) = self.window(Win::Torn(number)) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
    }
}

/// Where a window torn off opens: its title bar under the pointer, which let go of it at `dropped`
/// in `window`, as large as most of `window`, on the screen the pointer is on and inside the part
/// of it windows fill, the menu bar and the Dock left out. Where `window` has no place on a
/// screen, as a test's hasn't, beside `window` on its own display.
fn torn_bounds(
    window: &Window,
    dropped: Point<Pixels>,
    cx: &App,
) -> (Bounds<Pixels>, Option<gpui_kit::DisplayId>) {
    let from = window.bounds();
    let extent = size(
        (from.size.width * 0.8).max(LEAST.width),
        (from.size.height * 0.8).max(LEAST.height),
    );
    let on_screen =
        screen::point_of(window, dropped).and_then(|at| Some((at, screen::screen_at(at)?)));
    let Some((at, screen)) = on_screen else {
        let origin = from.origin + dropped - UNDER_POINTER;
        let display = window.display(cx).map(|display| display.id());
        return (Bounds::new(origin, extent), display);
    };
    let frame = inside(Bounds::new(at - UNDER_POINTER, extent), screen.fills);
    let local = Bounds::new(frame.origin - screen.frame.origin, frame.size);
    (local, Some(u64::from(screen.display).into()))
}

/// `frame` moved, and made smaller where it must be, to be inside `fills`.
pub(in crate::shell) fn inside(frame: Bounds<Pixels>, fills: Bounds<Pixels>) -> Bounds<Pixels> {
    let extent = size(
        frame.size.width.min(fills.size.width),
        frame.size.height.min(fills.size.height),
    );
    let room = fills.bottom_right() - point(extent.width, extent.height);
    let origin = point(
        frame.origin.x.clamp(fills.origin.x, room.x),
        frame.origin.y.clamp(fills.origin.y, room.y),
    );
    Bounds::new(origin, extent)
}

mod arrive;
mod elsewhere;
mod held;
#[cfg(test)]
mod tests;
