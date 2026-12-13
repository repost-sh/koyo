//! Tabs, worktrees and projects torn off the main window into windows of their own, and back.
//! Dragged out of the sidebar or the top rail, a tab of the main window opens in a whole window,
//! its sidebar listing the tab's project, and a worktree or a project with every tab on it; the
//! main window goes on listing it, dimmed, and shows in its place that it's open in another
//! window, which brings that window in front or it back. A window torn off that holds
//! nothing any more closes, and closing one gives the main window back what it held, where it
//! was: nothing in it stops.

use gpui_kit::{
    AnyElement, App, Bounds, Context, DispatchPhase, InteractiveElement as _, IntoElement,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Size, Styled as _, Window,
    WindowBounds, canvas, div, point, px, relative, size, transparent_black,
};
use std::rc::Rc;

use super::flight::Look;
use super::flight::card::{self, InHand};
use super::flight::look::{CARD, CARD_CORNERS};
use super::reorder::{TabHand, key_of};
use super::sidebar::ROUNDED;
use super::splits::{Dragged, DraggedPane};
use super::{Row, RowInHand, Shared, Shell, pictures};
use crate::model::{Spot, Win};
use crate::native::screen;
use crate::theme::Palette;
use arrive::ComingBack;

pub(in crate::shell) use arrive::open_torn;
pub(super) use elsewhere::{open_elsewhere, project_elsewhere, worktree_elsewhere};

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
    /// which selects it; the window it was in shrinks into its row as it closes (`arrive.rs`).
    pub(crate) fn restore_worktree(
        &mut self,
        at: (usize, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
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
        let held = (self.shared.read(cx).workspace.unit(at.0, at.1))
            .map(|unit| (unit.holder(), key_of(&unit.worktree.path)));
        match held {
            Some((Win::Torn(number), key)) => {
                let hand = self.row_hand.clone();
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            _ => back(self, cx),
        }
    }

    /// Brings the project at `project`, and every tab on it, back to the main window, which
    /// selects it; the window it was in shrinks into its row as it closes (`arrive.rs`).
    pub(crate) fn restore_project(
        &mut self,
        project: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                let held =
                    (shared.workspace.projects.get(project)).map(crate::model::Project::held);
                if let Some(number) = held.and_then(Win::torn)
                    && shared.workspace.restore_project_to_main(project)
                {
                    shared.shut(number, cx);
                    cx.notify();
                }
            });
            cx.notify();
        };
        let held = (self.shared.read(cx).workspace.projects.get(project))
            .map(|held| (held.held(), key_of(&held.path)));
        match held {
            Some((Win::Torn(number), key)) => {
                let hand = self.row_hand.clone();
                let back = Box::new(back);
                self.come_back(number, ComingBack { hand, key, back }, window, cx);
            }
            _ => back(self, cx),
        }
    }

    /// Brings the tab at `at` back to the main window, which shows it; the window it was in
    /// shrinks into its row as it closes, if it held nothing else (`arrive.rs`).
    pub(crate) fn restore_tab(
        &mut self,
        at: (usize, usize, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let back = move |shell: &mut Shell, cx: &mut Context<Shell>| {
            shell.shared.update(cx, |shared, cx| {
                if shared.workspace.restore_to_main(at) {
                    cx.notify();
                }
            });
            cx.notify();
        };
        let closes = {
            let workspace = &self.shared.read(cx).workspace;
            let spot = Spot::Checkout(at.0, at.1, at.2);
            let unit = workspace
                .projects
                .get(at.0)
                .and_then(|held| held.branches.get(at.1));
            let key = unit
                .and_then(|unit| unit.tabs().get(at.2))
                .map(|tab| tab.first().id);
            let number = workspace.holder_of(spot).torn();
            key.zip(number).filter(|_| workspace.holds_alone(spot))
        };
        match closes {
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

/// What follows a tab, a worktree or a project in hand, and hears it let go where nothing in the
/// window takes it. Off its list, its card follows the pointer over every window
/// (`flight/card.rs`).
/// Let go outside the sidebar and the top rail, inside the window or outside it, and not on a
/// side of a pane, which splits it, it's torn off into a window of its own
/// (`TabHand::leaves_at`), which grows out of its card; let go anywhere else, its card goes.
/// Painted first, at the window's root, it hears the pointer last, after every drop target had
/// its turn; only while something's dragged. Once nothing is, a card left up goes.
pub(super) fn heard_let_go(shell: &Shell, cx: &Context<Shell>) -> impl IntoElement {
    let hands = (shell.tab_hand.clone(), shell.row_hand.clone());
    let me = cx.weak_entity();
    let listen = move |_: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        if !cx.has_active_drag() {
            if card::is_up(cx) {
                cx.defer(card::put_down);
            }
            return;
        }
        let (following, noting) = (hands.clone(), me.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let at = event.position;
            let held = in_hand(&following, cx);
            card::follow(window, at, held, cx);
            let main = |shell: &Shell| shell.win == Win::Main;
            let tab = cx.active_drag_value::<DraggedPane>();
            let tab = tab.is_some_and(|held| matches!(held.what, Dragged::Tab(..)));
            let row = cx.active_drag_value::<RowInHand>().is_some();
            let _ = noting.update(cx, |shell, cx| {
                let tabs = shell.tab_hand.note_pointer(at, tab && main(shell));
                let rows = shell.row_hand.note_pointer(at, row && main(shell));
                if tabs | rows {
                    cx.notify();
                }
            });
        });
        let ((tabs, rows), me) = (hands.clone(), me.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let at = event.position;
            let tab = cx.active_drag_value::<DraggedPane>().map(|held| held.what);
            let row = cx
                .active_drag_value::<RowInHand>()
                .map(|held| held.row.clone());
            let _ = me.update(cx, |shell, cx| match (tab, row) {
                (Some(Dragged::Tab(p, b, t)), _) if tabs.leaves_at(at) => {
                    shell.tear_off_tab((p, b, t), at, window, cx);
                }
                (_, Some(Row::Project(project))) if rows.leaves_at(at) => {
                    shell.tear_off_project(&project, at, window, cx);
                }
                (_, Some(Row::Worktree(worktree))) if rows.leaves_at(at) => {
                    shell.tear_off_worktree(&worktree, at, window, cx);
                }
                _ => card::put_down(cx),
            });
        });
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

/// What's in hand, for its card, while letting go of it would tear it off: a tab of a
/// checkout's, a project or a worktree, held outside where the window keeps it
/// (`TabHand::tearing`); none for anything else, or anywhere else.
fn in_hand((tabs, rows): &(Rc<TabHand>, Rc<TabHand>), cx: &App) -> Option<InHand> {
    if let Some(held) = cx.active_drag_value::<DraggedPane>() {
        if !matches!(held.what, Dragged::Tab(..)) || tabs.tearing().is_none() {
            return None;
        }
        let (grab, row) = tabs.row_in_hand()?;
        let picture = (held.faces.first()).and_then(|face| pictures::of(face.id, cx));
        let faces = held.faces.clone().into();
        let look = Look::Card { faces, picture };
        return Some(InHand {
            look,
            card: CARD,
            grab,
            row,
            corners: (ROUNDED, CARD_CORNERS),
        });
    }
    let held = cx.active_drag_value::<RowInHand>()?;
    rows.tearing()?;
    let (grab, row) = rows.row_in_hand()?;
    let card = size(row.width.min(px(220.)), px(super::flight::look::HEAD));
    Some(InHand {
        look: Look::Chip(held.name.clone()),
        card,
        grab,
        row,
        corners: (ROUNDED, ROUNDED),
    })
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
fn inside(frame: Bounds<Pixels>, fills: Bounds<Pixels>) -> Bounds<Pixels> {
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
#[cfg(test)]
mod tests;
