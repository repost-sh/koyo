//! A tab, a worktree or a project in hand away from where the window keeps it, as a card over the
//! app's windows that follows the pointer, so it leaves the window it was taken from whole rather
//! than cut at its edge. The card grows out of the tab where it shows, its row on its list or its
//! chip under the pointer, into the card under the pointer; back where the window keeps it, the
//! card shrinks into the tab where it shows then, following it there, and goes. Let go where it's
//! torn off, the card is what its window grows out of (`shell/torn/arrive.rs`); let go anywhere
//! else, it goes at once.

use std::time::Duration;

use gpui_kit::{
    App, BorrowAppContext as _, Bounds, Global, Pixels, Point, Size, Window, point, px,
};

use super::{Ease, Flight, Look, MORPH, Shape, Sprite, stage_round};
use crate::native::screen;

/// What's in hand, as its card follows it: where it shows now, its row or its chip, from the
/// pointer; and, while letting go of it would tear it off, its card.
pub(in crate::shell) struct InHand {
    pub shows: Bounds<Pixels>,
    pub card: Option<CardOf>,
}

/// The card of what's in hand: how it looks and how large it is, a tab's about a window's shape
/// and a project's a row's; where the pointer holds it, from its corner; and how round the
/// row's corners are, and the card's.
pub(in crate::shell) struct CardOf {
    pub look: Look,
    pub size: Size<Pixels>,
    pub grab: Point<Pixels>,
    pub corners: (f32, f32),
}

/// What's done once the card is seen over what's in hand.
pub(in crate::shell) type Seen = Box<dyn FnOnce(&mut App)>;

/// The card up.
struct Up {
    flight: Flight,
    /// Where the stage's top left is, from the pointer.
    from_pointer: Point<Pixels>,
    /// The card, and the row or the chip it goes back into, from the pointer.
    card: Bounds<Pixels>,
    back_to: Bounds<Pixels>,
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

/// Follows the pointer at `at` in `window`, which a drag started in, with `held` in hand: with
/// its card, the card there, grown out of where it shows as it comes, `seen` once it's seen over
/// it, or at once where none can be; without, the card shrinks into where it shows and goes.
pub(in crate::shell) fn follow(
    window: &Window,
    at: Point<Pixels>,
    held: Option<InHand>,
    seen: Seen,
    cx: &mut App,
) {
    let Some(held) = held else {
        return;
    };
    match screen::point_of(window, at) {
        Some(pointer) => step(pointer, held, seen, cx),
        None if held.card.is_some() => seen(cx),
        None => {}
    }
}

/// The card of `held` with the pointer at `pointer` on the screen, as [`follow`] has it.
fn step(pointer: Point<Pixels>, held: InHand, seen: Seen, cx: &mut App) {
    let morph = if cx.reduce_motion() {
        Duration::ZERO
    } else {
        MORPH
    };
    cx.default_global::<Card>();
    let seen = cx.update_global::<Card, _>(|card, cx| match (held.card, card.up.as_mut()) {
        (Some(of), None) => {
            card.up = lift(pointer, held.shows, of, morph, cx);
            match &card.up {
                Some(up) => {
                    up.flight.once_seen(seen, cx);
                    None
                }
                None => Some(seen),
            }
        }
        (Some(_), Some(up)) => {
            if up.back {
                up.back = false;
                fly_to(up, pointer, (up.card, up.corners.1, 1.), morph, cx);
            }
            up.flight.move_to(pointer + up.from_pointer, cx);
            Some(seen)
        }
        (None, Some(up)) => {
            let to = held.shows;
            if !up.back || moved_by(up.back_to, to) > 0.5 {
                up.backs += u64::from(!up.back);
                (up.back, up.back_to) = (true, to);
                fly_to(up, pointer, (to, up.corners.0, 0.), morph, cx);
            }
            up.flight.move_to(pointer + up.from_pointer, cx);
            None
        }
        (None, None) => None,
    });
    if let Some(seen) = seen {
        seen(cx);
    }
}

/// Has `up` fly from wherever it is now to `to`, from the pointer at `pointer` on the screen, its
/// corners and how much of its picture shows there as `to` has them, over `morph`: back in its
/// row, it goes, unless it came off its list again meanwhile. Where `to` is past its stage, it
/// flies on in an overlay whose stage takes it in, the one it was in going once that's seen.
fn fly_to(
    up: &mut Up,
    pointer: Point<Pixels>,
    (to, corners, picture): (Bounds<Pixels>, f32, f32),
    morph: Duration,
    cx: &mut App,
) {
    let now = up.flight.now(cx);
    let (from, shape) = now.map_or(
        (
            up.card,
            Shape {
                size: up.card.size,
                corners: up.corners.1,
                picture: 1.,
            },
        ),
        |(at, shape)| (moved(at, up.from_pointer), shape),
    );
    let sprite = |stage: Point<Pixels>| {
        let way = (moved(from, -stage), moved(to, -stage));
        Sprite::new(up.look.clone(), way, (shape.corners, corners), morph)
            .picture((shape.picture, picture))
            .eased(Ease::Out)
    };
    let (back, turn) = (up.back, up.backs);
    let then = move |cx: &mut App| gone_back(back.then_some(turn), cx);
    let stage = Bounds::new(up.from_pointer, up.flight.stage().size);
    if within(to, stage) {
        return up.flight.fly(sprite(stage.origin), then, cx);
    }
    let staged = stage_round(&[from, to, up.card]);
    let on_screen = Bounds::new(pointer + staged.origin, staged.size);
    let Some(flight) = Flight::open(on_screen, sprite(staged.origin), cx) else {
        return;
    };
    flight.then(then, cx);
    let left = std::mem::replace(&mut up.flight, flight);
    up.flight.once_seen(move |cx| left.close(cx), cx);
    up.from_pointer = staged.origin;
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

/// The card `of` what's in hand, grown out of where it shows, `shows`, from the pointer at
/// `pointer` on the screen, over `morph`; none where no overlay opens.
fn lift(
    pointer: Point<Pixels>,
    shows: Bounds<Pixels>,
    of: CardOf,
    morph: Duration,
    cx: &mut App,
) -> Option<Up> {
    let card = card_at(&of);
    let stage = stage_round(&[shows, card]);
    let way = (moved(shows, -stage.origin), moved(card, -stage.origin));
    let sprite = Sprite::new(of.look.clone(), way, of.corners, morph)
        .picture((0., 1.))
        .eased(Ease::Out);
    let on_screen = Bounds::new(pointer + stage.origin, stage.size);
    Some(Up {
        flight: Flight::open(on_screen, sprite, cx)?,
        from_pointer: stage.origin,
        card,
        back_to: shows,
        corners: of.corners,
        look: of.look,
        back: false,
        backs: 0,
    })
}

/// Where the card `of` what's in hand is, from the pointer: held by its head as far in as the
/// pointer holds the row, as far in as it reaches.
fn card_at(of: &CardOf) -> Bounds<Pixels> {
    let across = of.grab.x.min(of.size.width - px(24.)).max(px(12.));
    let down = of.grab.y.min(px(super::look::HEAD) / 2.);
    Bounds::new(-point(across, down), of.size)
}

/// `rect` moved by `by`.
fn moved(rect: Bounds<Pixels>, by: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::new(rect.origin + by, rect.size)
}

/// How far `rect` is from `was`, at the furthest of its corners.
fn moved_by(was: Bounds<Pixels>, rect: Bounds<Pixels>) -> f32 {
    let (a, b) = (
        rect.origin - was.origin,
        rect.bottom_right() - was.bottom_right(),
    );
    [a.x, a.y, b.x, b.y]
        .map(|d| f32::from(d).abs())
        .into_iter()
        .fold(0., f32::max)
}

/// Whether `rect` is inside `stage`.
fn within(rect: Bounds<Pixels>, stage: Bounds<Pixels>) -> bool {
    stage.contains(&rect.origin) && stage.contains(&rect.bottom_right())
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
    let pointer = up.flight.stage().origin - up.from_pointer;
    Some(Landing {
        at: moved(up.card, pointer),
        pointer,
        flight: up.flight,
        look: up.look,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::{Bounds, TestAppContext, point, px, size};

    use super::{CardOf, InHand, card_at, is_up, step};
    use crate::shell::flight::Look;

    fn chip(grab: gpui_kit::Point<gpui_kit::Pixels>) -> CardOf {
        CardOf {
            look: Look::Chip("app".into()),
            size: size(px(212.), px(212.)),
            grab,
            corners: (10., 12.),
        }
    }

    #[gpui_kit::test]
    fn a_card_none_can_show_is_seen_at_once(cx: &mut TestAppContext) {
        let held = InHand {
            shows: Bounds::new(point(px(-50.), px(-17.)), size(px(240.), px(30.))),
            card: Some(chip(point(px(50.), px(17.)))),
        };
        let _app = crate::test_support::shell_on("flight-card-first", cx);
        let seen = Rc::new(Cell::new(false));
        let told = seen.clone();
        let seen_now = Box::new(move |_: &mut gpui_kit::App| told.set(true));
        cx.update(|cx| step(point(px(400.), px(300.)), held, seen_now, cx));
        cx.run_until_parked();
        assert!(
            !cx.update(|cx| is_up(cx)),
            "no overlay opens where a window has no NSWindow"
        );
        assert!(seen.get(), "what's in hand shows torn off at once");
    }

    #[test]
    fn a_card_is_held_by_its_head_where_the_pointer_took_hold_of_the_row() {
        assert_eq!(
            card_at(&chip(point(px(30.), px(12.)))).origin,
            point(px(-30.), px(-12.)),
            "by its head, as far in"
        );
        assert_eq!(
            card_at(&chip(point(px(220.), px(20.)))).origin,
            point(px(-188.), px(-17.5)),
            "no further in than its width and head reach"
        );
    }
}
