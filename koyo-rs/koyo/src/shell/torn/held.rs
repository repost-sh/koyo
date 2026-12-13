//! What's in hand in a window while it's dragged: a tab, a worktree or a project, its card
//! following the pointer over every window (`shell/flight/card.rs`), and where it's let go.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, IntoElement, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Styled as _, Window, canvas, px, size,
};

use crate::model::Workspace;
use crate::shell::flight::Look;
use crate::shell::flight::card::{self, CardOf, InHand, Turn};
use crate::shell::flight::look::{CARD, CARD_CORNERS, HEAD};
use crate::shell::reorder::TabHand;
use crate::shell::sidebar::ROUNDED;
use crate::shell::splits::{Dragged, DraggedPane};
use crate::shell::{RowInHand, Shell, pictures};

/// What follows a tab, a worktree or a project in hand in a window, and hears it let go where
/// nothing in the window takes it, which tears off what the window holds. Off its list, its card
/// follows the pointer over every window (`flight/card.rs`). Let go outside the sidebar and the
/// top rail, inside the window or outside it, and not on a side of a pane, which splits it, it's
/// torn off into a window of its own (`TabHand::leaves_at`), which grows out of its card; let go
/// anywhere else, its card goes. Painted first, at the window's root, it hears the pointer last,
/// after every drop target had its turn; only while something's dragged. Once nothing is, a card
/// left up goes.
pub(in crate::shell) fn heard_let_go(shell: &Shell, cx: &Context<Shell>) -> impl IntoElement {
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
            let (tabs, rows) = &following;
            let (tab, row) = noting.read_with(cx, tears_off).unwrap_or_default();
            if tabs.note_pointer(at, tab) | rows.note_pointer(at, row) {
                let _ = noting.update(cx, |_, cx| cx.notify());
            }
            let Some(held) = in_hand(&following, at, cx) else {
                return;
            };
            let (tabs, rows, shell) = (tabs.clone(), rows.clone(), noting.clone());
            let seen = move |cx: &mut App| {
                if tabs.card_seen() | rows.card_seen() {
                    let _ = shell.update(cx, |_, cx| cx.notify());
                }
            };
            card::follow(window, at, held, seen, cx);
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
                    let tear = |workspace: &mut Workspace, by| workspace.tear_tab(by, (p, b, t));
                    shell.tear_off(tear, at, window, cx);
                }
                (_, Some(row)) if rows.leaves_at(at) => {
                    shell.tear_off(|workspace, by| row.tear_off(workspace, by), at, window, cx);
                }
                _ => card::put_down(cx),
            });
        });
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

/// Whether this window, `shell`'s, holds what's in hand, a tab or a row, to tear it off: a tab of a
/// checkout's or a project or a worktree it holds ([`Workspace::may_tear`]).
fn tears_off(shell: &Shell, cx: &App) -> (bool, bool) {
    let (workspace, by) = (&shell.shared.read(cx).workspace, shell.win);
    let tab = cx
        .active_drag_value::<DraggedPane>()
        .is_some_and(|held| match held.what {
            Dragged::Tab(project, branch, tab) => {
                workspace.may_tear_tab(by, (project, branch, tab))
            }
            Dragged::Pane(_) | Dragged::Loose => false,
        });
    let row = cx.active_drag_value::<RowInHand>();
    (
        tab,
        row.is_some_and(|held| held.row.may_tear(workspace, by)),
    )
}

/// What's in hand with the pointer at `at`, for its card: a tab of a checkout's, a project or a
/// worktree, where it shows from the pointer and what its card is to do; none for anything
/// else, or while no card is up nor would come up (`TabHand::tearing`).
fn in_hand(
    (tabs, rows): &(Rc<TabHand>, Rc<TabHand>),
    at: Point<Pixels>,
    cx: &App,
) -> Option<InHand> {
    let up = card::is_up(cx);
    if let Some(held) = cx.active_drag_value::<DraggedPane>() {
        if !matches!(held.what, Dragged::Tab(..)) {
            return None;
        }
        let card = || {
            let picture = (held.faces.first()).and_then(|face| pictures::of(face.id, cx));
            CardOf {
                look: Look::Card {
                    faces: held.faces.clone().into(),
                    picture,
                },
                size: CARD,
                grab: tabs.grabbed(),
                corners: (ROUNDED, CARD_CORNERS),
            }
        };
        let turn = turn(tabs.tearing().is_some(), up, card)?;
        let shows = tabs.shows_at(at)? - at;
        return Some(InHand { shows, turn });
    }
    let held = cx.active_drag_value::<RowInHand>()?;
    let row = rows.shows_at(at)?;
    let card = || CardOf {
        look: Look::Chip(held.name.clone()),
        size: size(row.size.width.min(px(220.)), px(HEAD)),
        grab: rows.grabbed(),
        corners: (ROUNDED, ROUNDED),
    };
    let turn = turn(rows.tearing().is_some(), up, card)?;
    Some(InHand {
        shows: row - at,
        turn,
    })
}

/// What the card of what's in hand is to do, letting go of it tearing it off as `tearing` says
/// and a card being up as `up` says: none while neither, as nothing's to be done.
fn turn(tearing: bool, up: bool, card: impl FnOnce() -> CardOf) -> Option<Turn> {
    match (tearing, up) {
        (true, false) => Some(Turn::Up(card())),
        (true, true) => Some(Turn::Stay),
        (false, true) => Some(Turn::Back),
        (false, false) => None,
    }
}
