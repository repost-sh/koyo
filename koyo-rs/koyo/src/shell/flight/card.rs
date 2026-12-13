//! A tab or a project in hand off its list, as a card over the app's windows that follows the
//! pointer, so it leaves the window it was taken from whole rather than cut at its edge. Pulled
//! off its list, its row grows into the card under the pointer; back over the list, the card
//! shrinks into the row, which the list draws in hand from then on, and goes. Let go where it's
//! torn off, the card is what its window grows out of (`shell/torn/arrive.rs`); let go anywhere
//! else, it goes at once.

use std::time::Duration;

use gpui_kit::{
    App, BorrowAppContext as _, Bounds, Global, Pixels, Point, Size, Window, point, px,
};

use super::{Flight, Look, MORPH, Shape, Sprite, stage_round};
use crate::native::screen;

/// What's in hand off its list, as its card shows it, and its row as its list draws it.
pub(in crate::shell) struct InHand {
    pub look: Look,
    /// The card's size: a tab's is about a window's shape, a project's a row's.
    pub card: Size<Pixels>,
    /// Where the pointer holds the row, from its corner.
    pub grab: Point<Pixels>,
    pub row: Size<Pixels>,
    /// How round the row's corners are, and the card's.
    pub corners: (f32, f32),
}

/// The card up.
struct Up {
    flight: Flight,
    /// Where the stage's top left is, from the pointer.
    from_pointer: Point<Pixels>,
    /// The row and the card, in the stage.
    row: Bounds<Pixels>,
    card: Bounds<Pixels>,
    /// How round the row's corners are, and the card's.
    corners: (f32, f32),
    look: Look,
    /// Whether it's shrinking back into its row, to go once it's there.
    back: bool,
    /// How many times it has gone back into its row: the turn that has it go once it's there,
    /// unless it came off its list again meanwhile.
    backs: u64,
}

/// The card of what's in hand, while one's up.
#[derive(Default)]
struct Card {
    up: Option<Up>,
}

impl Global for Card {}

/// A card let go where its window opens: the overlay it's in, where it is on the screen and how
/// it looks, for the window to grow out of.
pub(in crate::shell) struct Landing {
    pub flight: Flight,
    pub at: Bounds<Pixels>,
    pub look: Look,
    /// Where the pointer let go of it, on the screen.
    pub pointer: Point<Pixels>,
}

/// Follows the pointer at `at` in `window`, which a drag started in: with `held` off its list,
/// its card there, grown out of its row as it comes off; without, back on its list, the card
/// shrinks into its row and goes.
pub(in crate::shell) fn follow(
    window: &Window,
    at: Point<Pixels>,
    held: Option<InHand>,
    cx: &mut App,
) {
    if held.is_none() && !is_up(cx) {
        return;
    }
    if let Some(pointer) = screen::point_of(window, at) {
        step(pointer, held, cx);
    }
}

/// The card of what's in hand with the pointer at `pointer` on the screen, as [`follow`] has it.
fn step(pointer: Point<Pixels>, held: Option<InHand>, cx: &mut App) {
    let morph = if cx.reduce_motion() {
        Duration::ZERO
    } else {
        MORPH
    };
    cx.default_global::<Card>();
    cx.update_global::<Card, _>(|card, cx| match (held, card.up.as_mut()) {
        (Some(held), None) => card.up = lift(pointer, held, morph, cx),
        (Some(_), Some(up)) if up.back => {
            up.back = false;
            turn(up, (up.card, up.corners.1, 1.), morph, cx);
            up.flight.move_to(pointer + up.from_pointer, cx);
        }
        (None, Some(up)) if !up.back => {
            up.back = true;
            up.backs += 1;
            turn(up, (up.row, up.corners.0, 0.), morph, cx);
            up.flight.move_to(pointer + up.from_pointer, cx);
        }
        (_, Some(up)) => up.flight.move_to(pointer + up.from_pointer, cx),
        (None, None) => {}
    });
}

/// Turns `up` toward `to`, the card or its row, its corners and how much of its picture shows
/// there, from wherever it is now, over `morph`; back in its row, it goes, unless it came off its
/// list again meanwhile.
fn turn(
    up: &Up,
    (to, corners, picture): (Bounds<Pixels>, f32, f32),
    morph: Duration,
    cx: &mut App,
) {
    let (from, shape) = up.flight.now(cx).unwrap_or((
        up.card,
        Shape {
            size: up.card.size,
            corners: up.corners.1,
            picture: 1.,
        },
    ));
    let sprite = Sprite::new(up.look.clone(), (from, to), (shape.corners, corners), morph)
        .picture((shape.picture, picture));
    let (back, turn) = (up.back, up.backs);
    up.flight
        .fly(sprite, move |cx| gone_back(back.then_some(turn), cx), cx);
}

/// Has the card that went back into its row on turn `back` go, now it's there, unless it came
/// off its list again since.
fn gone_back(back: Option<u64>, cx: &mut App) {
    let Some(turn) = back else {
        return;
    };
    let card = cx.default_global::<Card>();
    let gone = (card.up.as_ref()).is_some_and(|up| up.back && up.backs == turn);
    if gone && let Some(up) = card.up.take() {
        up.flight.close(cx);
    }
}

/// The card of `held`, grown out of its row under the pointer at `pointer` on the screen, over
/// `morph`; none where no overlay opens.
fn lift(pointer: Point<Pixels>, held: InHand, morph: Duration, cx: &mut App) -> Option<Up> {
    let (row, card) = rects(&held);
    let stage = stage_round(&[row, card]);
    let (row, card) = (moved(row, -stage.origin), moved(card, -stage.origin));
    let on_screen = Bounds::new(pointer + stage.origin, stage.size);
    let sprite = Sprite::new(held.look.clone(), (row, card), held.corners, morph).picture((0., 1.));
    Some(Up {
        flight: Flight::open(on_screen, sprite, cx)?,
        from_pointer: stage.origin,
        row,
        card,
        corners: held.corners,
        look: held.look,
        back: false,
        backs: 0,
    })
}

/// `held`'s row and card from the pointer: the row where the pointer holds it, the card held as
/// far into its head, as far in as it reaches.
fn rects(held: &InHand) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let row = Bounds::new(-held.grab, held.row);
    let across = held.grab.x.min(held.card.width - px(24.)).max(px(12.));
    let down = held.grab.y.min(px(super::look::HEAD) / 2.);
    let card = Bounds::new(-point(across, down), held.card);
    (row, card)
}

/// `rect` moved by `by`.
fn moved(rect: Bounds<Pixels>, by: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(rect.origin + by, rect.size)
}

/// Lets go of the card in hand, if one's up: let go anywhere but where its window opens, or the
/// drag over.
pub(in crate::shell) fn put_down(cx: &mut App) {
    let up = cx
        .try_global::<Card>()
        .is_some_and(|card| card.up.is_some());
    if up && let Some(up) = cx.global_mut::<Card>().up.take() {
        up.flight.close(cx);
    }
}

/// Whether a card is up.
pub(in crate::shell) fn is_up(cx: &App) -> bool {
    cx.try_global::<Card>()
        .is_some_and(|card| card.up.is_some())
}

/// The card in hand let go where its window opens, for that to grow out of; none if none is up,
/// or it was going back into its row.
pub(in crate::shell) fn land(cx: &mut App) -> Option<Landing> {
    if !is_up(cx) {
        return None;
    }
    let up = cx.global_mut::<Card>().up.take()?;
    if up.back {
        up.flight.close(cx);
        return None;
    }
    let stage = up.flight.stage().origin;
    Some(Landing {
        at: moved(up.card, stage),
        pointer: stage - up.from_pointer,
        flight: up.flight,
        look: up.look,
    })
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, TestAppContext, point, px, size};

    use super::{InHand, is_up, rects, step};
    use crate::shell::flight::Look;

    #[gpui_kit::test]
    fn the_first_tab_off_its_list_has_its_card_looked_for_before_any_was_up(
        cx: &mut TestAppContext,
    ) {
        let held = InHand {
            look: Look::Chip("app".into()),
            card: size(px(212.), px(212.)),
            grab: point(px(50.), px(17.)),
            row: size(px(240.), px(30.)),
            corners: (10., 12.),
        };
        let _app = crate::test_support::shell_on("flight-card-first", cx);
        cx.update(|cx| step(point(px(400.), px(300.)), Some(held), cx));
        cx.run_until_parked();
        assert!(
            !cx.update(|cx| is_up(cx)),
            "no overlay opens where a window has no NSWindow"
        );
    }

    #[test]
    fn a_row_and_its_card_are_held_where_the_pointer_took_hold_of_the_row() {
        let held = InHand {
            look: Look::Chip("app".into()),
            card: size(px(212.), px(212.)),
            grab: point(px(30.), px(12.)),
            row: size(px(240.), px(28.)),
            corners: (10., 12.),
        };
        let (row, card) = rects(&held);
        assert_eq!(row, Bounds::new(point(px(-30.), px(-12.)), held.row));
        assert_eq!(
            card.origin,
            point(px(-30.), px(-12.)),
            "by its head, as far in"
        );

        let far = InHand {
            grab: point(px(220.), px(20.)),
            ..held
        };
        let (_, card) = rects(&far);
        assert_eq!(
            card.origin,
            point(px(-188.), px(-17.5)),
            "no further in than its width and head reach"
        );
    }
}
