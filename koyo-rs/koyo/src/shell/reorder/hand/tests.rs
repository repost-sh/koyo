use gpui_kit::{point, size};

use super::*;

/// The list `strip` lays out: a checkout's tabs.
const STRIP: List = List::Checkout(0, 0);

/// `count` tabs 100 wide in a strip, keyed from 100.
fn strip(count: usize) -> (Laid, Vec<Bounds<Pixels>>) {
    let slots = (0..count)
        .map(|at| Bounds {
            origin: point(px(at as f32 * 100.), px(0.)),
            size: size(px(100.), px(28.)),
        })
        .collect();
    let list = Laid {
        id: STRIP,
        holds: Holds::Tabs {
            accent: Hsla::default(),
        },
        axis: Axis::Horizontal,
        keys: (100..).take(count).collect(),
        bounds: Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(count as f32 * 100.), px(28.)),
        },
    };
    (list, slots)
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[test]
fn a_tab_moves_past_the_edge_of_a_tab_and_joins_its_middle() {
    let hand = TabHand::default();
    let (list, slots) = strip(3);
    hand.take(STRIP, 100, 0, (point(px(50.), px(0.)), Axis::Horizontal));
    let place = |x| hand.place(&list, &slots, at(x, 14.), true).unwrap();
    let held = place(115.);
    assert_eq!((held.to, held.join), (0, None), "not into its middle yet");
    let held = place(140.);
    assert_eq!(
        held.join,
        Some(Join {
            onto: 1,
            after: false
        }),
        "its left half"
    );
    assert_eq!(held.to, 0, "the tab joined stays where it is");
    assert!(hand.joining());
    let held = place(170.);
    assert_eq!(
        held.join,
        Some(Join {
            onto: 1,
            after: true
        }),
        "its right half"
    );
    let held = place(190.);
    assert_eq!(
        (held.to, held.join),
        (1, None),
        "into its far edge, past it"
    );
    assert!(!hand.joining());
    let held = place(240.);
    assert_eq!(
        held.join,
        Some(Join {
            onto: 2,
            after: false
        })
    );
    assert_eq!(held.to, 1, "the tab passed stays out of the way");
    assert_eq!(
        hand.release(STRIP),
        Some(Drop::Join {
            from: 0,
            onto: 2,
            after: false
        })
    );
    assert!(hand.holding().is_none());

    hand.take(STRIP, 102, 2, (point(px(50.), px(0.)), Axis::Horizontal));
    let held = hand.place(&list, &slots, at(10., 14.), true).unwrap();
    assert_eq!((held.pos, held.to, held.join), (px(0.), 0, None));
    assert_eq!(hand.release(STRIP), Some(Drop::Move { from: 2, to: 0 }));
}

#[test]
fn a_tab_pulled_off_its_list_goes_back_and_does_nothing_there() {
    let hand = TabHand::default();
    let (list, slots) = strip(2);
    hand.take(STRIP, 100, 0, (point(px(50.), px(0.)), Axis::Horizontal));
    assert!(!hand.chip_shows(), "on its list the tab itself is in hand");
    hand.place(&list, &slots, at(150., 40.), true);
    assert!(
        !hand.chip_shows(),
        "a little below the strip is still on it"
    );
    let held = hand.place(&list, &slots, at(150., 80.), true).unwrap();
    assert!(held.off && held.join.is_none() && held.to == 0 && held.pos == px(0.));
    assert!(hand.chip_shows());
    hand.place(&list, &slots, at(150., 40.), true);
    assert!(hand.chip_shows(), "back near the strip it's still off");
    hand.place(&list, &slots, at(150., 14.), true);
    assert!(!hand.chip_shows(), "over the strip it's back on");
    hand.place(&list, &slots, at(150., 80.), true);
    assert_eq!(hand.release(STRIP), None);
}

#[test]
fn a_worktree_only_moves_and_stays_on_its_list_wherever_the_pointer_goes() {
    let hand = TabHand::default();
    let slots = [(0., 36.), (36., 112.), (148., 36.)].map(|(top, height)| Bounds {
        origin: point(px(0.), px(top)),
        size: size(px(240.), px(height)),
    });
    let list = Laid {
        id: List::Worktrees(0),
        holds: Holds::Rows { leaves: false },
        axis: Axis::Vertical,
        keys: vec![1, 2, 3],
        bounds: Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(240.), px(184.)),
        },
    };
    hand.take(
        List::Worktrees(0),
        1,
        0,
        (point(px(0.), px(18.)), Axis::Vertical),
    );
    let place = |x, y| hand.place(&list, &slots, at(x, y), true).unwrap();
    let held = place(120., 70.);
    assert_eq!(
        (held.to, held.join),
        (0, None),
        "over the middle: no joining"
    );
    assert_eq!(place(120., 100.).to, 1, "past the open one's middle");
    let held = place(120., 400.);
    assert!(!held.off, "past the list's end it's still on it");
    assert_eq!((held.to, held.pos), (2, px(184. - 36.)), "last, at the end");
    assert!(!place(900., 400.).off, "nor taken off sideways");
    assert!(!hand.chip_shows());
    assert_eq!(
        hand.release(List::Worktrees(0)),
        Some(Drop::Move { from: 0, to: 2 })
    );
}

#[test]
fn a_list_leaves_another_lists_tab_alone_and_lets_go_once_the_drag_is_over() {
    let hand = TabHand::default();
    let (list, slots) = strip(2);
    hand.take(
        List::Checkout(0, 1),
        500,
        0,
        (point(px(10.), px(0.)), Axis::Horizontal),
    );
    assert!(hand.place(&list, &slots, at(50., 14.), true).is_none());
    assert_eq!(
        hand.holding(),
        Some(500),
        "the other list's tab stays in hand"
    );
    assert_eq!(hand.release(STRIP), None);

    hand.take(STRIP, 101, 1, (point(px(10.), px(0.)), Axis::Horizontal));
    assert!(hand.place(&list, &slots, at(50., 14.), false).is_none());
    assert!(hand.holding().is_none(), "gpui's drag is over");
    assert!(hand.settling(STRIP));
}

#[test]
fn a_tab_in_hand_shows_under_the_pointer_on_its_list_and_as_its_chip_off_it() {
    let hand = TabHand::default();
    let (list, slots) = strip(3);
    hand.take(STRIP, 100, 0, (point(px(30.), px(10.)), Axis::Horizontal));
    hand.place(&list, &slots, at(120., 14.), true);
    hand.row_drawn(Bounds::new(at(90., 0.), size(px(100.), px(28.))));
    assert_eq!(
        hand.shows_at(at(150., 20.)),
        Some(Bounds::new(at(120., 0.), size(px(100.), px(28.)))),
        "its row where the pointer holds it along the strip, in the strip across it"
    );
    assert_eq!(
        hand.shows_at(at(400., 20.)).map(|row| row.origin),
        Some(at(200., 0.)),
        "no further than the strip's end"
    );
    hand.place(&list, &slots, at(120., 90.), true);
    hand.chip_drawn(Bounds::new(at(-12., -14.), size(px(80.), px(28.))));
    assert_eq!(
        hand.shows_at(at(300., 200.)),
        Some(Bounds::new(at(288., 186.), size(px(80.), px(28.)))),
        "off it, its chip under the pointer"
    );
}

#[test]
fn a_tab_tearing_shows_torn_once_its_card_is_seen() {
    let hand = TabHand::default();
    let (list, slots) = strip(2);
    hand.keeps_at(
        Keep::TopRail,
        Bounds::new(at(0., 0.), size(px(200.), px(40.))),
    );
    hand.take(STRIP, 100, 0, (point(px(30.), px(10.)), Axis::Horizontal));
    hand.place(&list, &slots, at(50., 90.), true);
    assert!(hand.note_pointer(at(50., 90.), true));
    assert_eq!(hand.tearing(), Some(100));
    assert_eq!(hand.torn(), None, "not before its card is seen");
    assert!(hand.card_seen());
    assert_eq!(hand.torn(), Some(100));
    assert!(!hand.card_seen(), "seen once");
    hand.note_pointer(at(50., 10.), true);
    hand.note_pointer(at(50., 90.), true);
    assert_eq!(
        hand.torn(),
        None,
        "torn off again, its card is waited for again"
    );
}
