//! Tabs, worktrees and projects torn off the main window into windows of their own, and back.
//! Dragged out of the sidebar or the top rail, a tab of the main window opens in a whole window,
//! its sidebar listing the tab's project, and a worktree or a project with every tab on it; the
//! main window goes on listing it, dimmed, and shows in its place that it's open in another
//! window, which brings that window in front or it back. A window torn off that holds
//! nothing any more closes, and closing one gives the main window back what it held, where it
//! was: nothing in it stops.

use gpui_kit::{
    AnyElement, App, Bounds, Context, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Point, Size, Styled as _, Window, WindowBounds, div, point, px,
    relative, size, transparent_black,
};

use super::flight::card;
use super::reorder::key_of;
use super::splits::{Dragged, DraggedPane};
use super::{Shared, Shell};
use crate::model::{Spot, Win};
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
    /// Tears the tab at `at`, as `(project, branch, tab)`, off into a window of its own, opened
    /// where it was let go, `dropped` in this window, on the same screen. Only the main window's
    /// tabs are torn off; a window torn off keeps its own.
    pub(crate) fn tear_off_tab(
        &mut self,
        at: (usize, usize, usize),
        dropped: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.win != Win::Main {
            return;
        }
        let torn = self.shared.update(cx, |shared, cx| {
            let torn = shared.workspace.tear_tab(at);
            cx.notify();
            torn
        });
        let Some(number) = torn else {
            return;
        };
        self.open_where_dropped(number, dropped, window, cx);
    }

    /// Opens the window torn off with `number` where what it holds was let go, `dropped` in this
    /// window, on the same screen, growing out of its card.
    fn open_where_dropped(
        &self,
        number: u64,
        dropped: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (bounds, display) = torn_bounds(window, dropped, cx);
        let shared = self.shared.clone();
        let placed = (WindowBounds::Windowed(bounds), display);
        let landing = card::land(cx);
        let landing = arrive::grows_from(window, landing, cx);
        cx.defer(move |cx| open_torn(&shared, number, placed, landing, cx));
    }

    /// Brings the window holding the tab at `at` in front: what the main window's place of a tab
    /// open in another window offers.
    pub(crate) fn go_to_window(&self, at: (usize, usize, usize), cx: &mut App) {
        let holder = (self.shared.read(cx).workspace).holder_of(Spot::Checkout(at.0, at.1, at.2));
        self.bring_in_front(Some(holder), cx);
    }

    /// Tears the project with its main checkout at `project` off into a window of its own, with
    /// every tab on it, opened where it was let go, `dropped` in this window. Only the main
    /// window's projects are torn off.
    pub(crate) fn tear_off_project(
        &mut self,
        project: &std::path::Path,
        dropped: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.win != Win::Main {
            return;
        }
        let torn = self.shared.update(cx, |shared, cx| {
            let index = shared.workspace.project_index(project)?;
            let torn = shared.workspace.tear_project(index);
            cx.notify();
            torn
        });
        let Some(number) = torn else {
            return;
        };
        self.open_where_dropped(number, dropped, window, cx);
    }

    /// Tears the worktree at `worktree` off into a window of its own, with every tab on it, opened
    /// where it was let go, `dropped` in this window. Only the main window's worktrees are torn
    /// off.
    pub(crate) fn tear_off_worktree(
        &mut self,
        worktree: &std::path::Path,
        dropped: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.win != Win::Main {
            return;
        }
        let torn = self.shared.update(cx, |shared, cx| {
            let at = shared.workspace.unit_at(worktree)?;
            let torn = shared.workspace.tear_worktree(at);
            cx.notify();
            torn
        });
        let Some(number) = torn else {
            return;
        };
        self.open_where_dropped(number, dropped, window, cx);
    }

    /// Brings the worktree at `(project, branch)`, and every tab on it, back to the main window,
    /// which selects it; the window it was in shrinks into its row as it closes (`arrive.rs`). It's
    /// found by its folder once that's done, wherever it is by then.
    pub(crate) fn restore_worktree(
        &mut self,
        at: (usize, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((held, path)) = (self.shared.read(cx).workspace.unit(at.0, at.1))
            .map(|unit| (unit.holder(), unit.worktree.path.clone()))
        else {
            return;
        };
        let key = key_of(&path);
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                let Some(at) = shared.workspace.unit_at(&path) else {
                    return;
                };
                let unit = shared.workspace.unit(at.0, at.1);
                let held = unit.map(crate::model::BranchUnit::holder);
                if let Some(number) = held.and_then(Win::torn)
                    && shared.workspace.restore_worktree_to_main(at)
                {
                    shared.shut(number, cx);
                    cx.notify();
                }
            });
            cx.notify();
        };
        match held {
            Win::Torn(number) => {
                let hand = self.row_hand.clone();
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            Win::Main => back(self, cx),
        }
    }

    /// Brings the project at `project`, and every tab on it, back to the main window, which
    /// selects it; the window it was in shrinks into its row as it closes (`arrive.rs`). It's
    /// found by its folder once that's done, wherever it is by then.
    pub(crate) fn restore_project(
        &mut self,
        project: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((held, path)) = (self.shared.read(cx).workspace.projects.get(project))
            .map(|held| (held.held(), held.path.clone()))
        else {
            return;
        };
        let key = key_of(&path);
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                let Some(project) = shared.workspace.project_index(&path) else {
                    return;
                };
                let held = shared.workspace.projects[project].held();
                if let Some(number) = held.torn()
                    && shared.workspace.restore_project_to_main(project)
                {
                    shared.shut(number, cx);
                    cx.notify();
                }
            });
            cx.notify();
        };
        match held {
            Win::Torn(number) => {
                let hand = self.row_hand.clone();
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            Win::Main => back(self, cx),
        }
    }

    /// Brings the tab at `at` back to the main window, which shows it; the window it was in
    /// shrinks into its row as it closes, if it held nothing else (`arrive.rs`). It's found by its
    /// first pane once that's done, wherever it is by then.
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
        let closes = (workspace.holder_of(spot).torn()).filter(|_| workspace.holds_alone(spot));
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                let found = shared.workspace.find_pane(|pane| pane.id == key);
                if let Some((at, _)) = found
                    && shared.workspace.restore_to_main(at)
                {
                    cx.notify();
                }
            });
            cx.notify();
        };
        match closes.map(|number| (key, number)) {
            Some((key, number)) => {
                let hand = self.tab_hand.clone();
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            None => back(self, cx),
        }
    }

    /// The window torn off is closing: what it held is the main window's again.
    pub(super) fn give_back(&self, cx: &mut App) {
        let Some(number) = self.win.torn() else {
            return;
        };
        self.shared.update(cx, |shared, cx| {
            shared.workspace.forget_window(number);
            shared.window_closing(number);
            cx.notify();
        });
    }
}

impl Shell {
    /// The middle of a pane while something's in hand, in the main window: a tab of the window
    /// let go there opens in a window of its own, which it says while one's over it. A side of
    /// the pane splits it (`splits.rs`); the middle of a window torn off is no one's.
    pub(super) fn tear_zone(&self, p: Palette, cx: &Context<Self>) -> Option<AnyElement> {
        if self.win != Win::Main {
            return None;
        }
        let tab = |held: &dyn std::any::Any, _: &mut Window, _: &mut App| {
            let held = held.downcast_ref::<DraggedPane>();
            matches!(held.map(|held| held.what), Some(Dragged::Tab(..)))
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
            .drag_over::<DraggedPane>(move |style, held, _, _| match held.what {
                Dragged::Tab(..) => style
                    .bg(p.accent.opacity(0.12))
                    .border_2()
                    .border_color(p.accent.opacity(0.6))
                    .text_color(p.accent),
                Dragged::Pane(_) | Dragged::Loose => style,
            })
            .child("Open in New Window")
            .on_drop(cx.listener(|this, held: &DraggedPane, window, cx| {
                if let Dragged::Tab(project, branch, tab) = held.what {
                    let at = window.mouse_position();
                    this.tear_off_tab((project, branch, tab), at, window, cx);
                }
            }));
        Some(zone.into_any_element())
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
        self.shut(number, cx);
    }

    /// Closes the window torn off with `number`, which holds nothing any more, a moment from now.
    fn shut(&mut self, number: u64, cx: &mut Context<Self>) {
        let open = self.window(Win::Torn(number));
        self.window_closing(number);
        if let Some((handle, _)) = open {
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
