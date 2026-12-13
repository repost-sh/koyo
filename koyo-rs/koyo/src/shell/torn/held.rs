//! What's in hand in a window while it's dragged: a tab, a worktree or a project, its card
//! following the pointer over every window (`shell/flight/card.rs`), and where it's let go.

use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Context, DispatchPhase, IntoElement, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Styled as _, Window, canvas, px, size,
};

use crate::model::Win;
use crate::shell::flight::Look;
use crate::shell::flight::card::{self, CardOf, InHand};
use crate::shell::flight::look::{CARD, CARD_CORNERS, HEAD};
use crate::shell::reorder::TabHand;
use crate::shell::sidebar::ROUNDED;
use crate::shell::splits::{Dragged, DraggedPane};
use crate::shell::{Row, RowInHand, Shell, pictures};

/// What follows a tab, a worktree or a project in hand, and hears it let go where nothing in the
/// window takes it. Off its list, its card follows the pointer over every window
/// (`flight/card.rs`).
/// Let go outside the sidebar and the top rail, inside the window or outside it, and not on a
/// side of a pane, which splits it, it's torn off into a window of its own
/// (`TabHand::leaves_at`), which grows out of its card; let go anywhere else, its card goes.
/// Painted first, at the window's root, it hears the pointer last, after every drop target had
/// its turn; only while something's dragged. Once nothing is, a card left up goes.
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
            let held = in_hand(&following, at, cx);
            let seen = seen_over(&following, &noting);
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

/// What's done once the card of what's in hand is seen over it: its row shows it torn off from
/// then, its chip gone (`TabHand::torn`).
fn seen_over(
    (tabs, rows): &(Rc<TabHand>, Rc<TabHand>),
    shell: &gpui_kit::WeakEntity<Shell>,
) -> card::Seen {
    let (tabs, rows, shell) = (tabs.clone(), rows.clone(), shell.clone());
    Box::new(move |cx| {
        if tabs.card_seen() | rows.card_seen() {
            let _ = shell.update(cx, |_, cx| cx.notify());
        }
    })
}

/// What's in hand with the pointer at `at`, for its card: a tab of a checkout's, a project or a
/// worktree, where it shows from the pointer, and its card while letting go of it would tear it
/// off (`TabHand::tearing`); none for anything else.
fn in_hand(
    (tabs, rows): &(Rc<TabHand>, Rc<TabHand>),
    at: Point<Pixels>,
    cx: &App,
) -> Option<InHand> {
    let from_pointer = |shows: Bounds<Pixels>| Bounds::new(shows.origin - at, shows.size);
    if let Some(held) = cx.active_drag_value::<DraggedPane>() {
        if !matches!(held.what, Dragged::Tab(..)) {
            return None;
        }
        let shows = from_pointer(tabs.shows_at(at)?);
        let card = tabs.tearing().map(|_| {
            let picture = (held.faces.first()).and_then(|face| pictures::of(face.id, cx));
            let faces = held.faces.clone().into();
            CardOf {
                look: Look::Card { faces, picture },
                size: CARD,
                grab: tabs.grabbed(),
                corners: (ROUNDED, CARD_CORNERS),
            }
        });
        return Some(InHand { shows, card });
    }
    let held = cx.active_drag_value::<RowInHand>()?;
    let row = rows.shows_at(at)?;
    let card = rows.tearing().map(|_| CardOf {
        look: Look::Chip(held.name.clone()),
        size: size(row.size.width.min(px(220.)), px(HEAD)),
        grab: rows.grabbed(),
        corners: (ROUNDED, ROUNDED),
    });
    Some(InHand {
        shows: from_pointer(row),
        card,
    })
}
