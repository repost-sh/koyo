//! What flies over the app's windows, drawn in a window of its own over every other, see-through
//! and click-through, the overlay: a tab in hand off its list, as a card of the window it would
//! open in (`card.rs`), which follows the pointer out of the window it was taken from; a window's
//! picture growing out of that card as the window opens where it was let go, or shrinking from
//! where it was into its row in the main window as its tabs come back (`shell/torn/`).
//!
//! Each flight is one sprite, its look drawn at a rectangle moving from where it starts to where
//! it lands, all in the overlay, whose own frame on the screen, its stage, takes in both. Where
//! things are on the screen is in points from the main screen's top left (`native/screen.rs`).
//! What owns a flight lands it: it's drawn as it goes, and nothing happens as it's drawn. With
//! motion reduced, a window neither grows nor shrinks, and a card turns into its row and back at
//! once; where a window has no `NSWindow`, as a test's hasn't, nothing is drawn over the windows,
//! and whatever would have flown is done at once.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    App, AppContext as _, AsyncApp, Bounds, Context, IntoElement, ParentElement as _, Pixels,
    Point, Render, Styled as _, Task, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, point, px,
};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::native::screen::{self, Mover};
use crate::theme;

pub(super) mod card;
pub(super) mod look;

pub(super) use look::{Lights, Look, Shape};

/// How long a row in hand takes to turn into its card, or back, easing out ([`Ease::Out`]); a
/// window's picture to grow out of the card it was let go as; and to shrink into its row: each
/// quick off the mark and gliding in ([`spring`]), as the recording has them.
const MORPH: Duration = Duration::from_millis(260);
pub(super) const GROW: Duration = Duration::from_millis(290);
pub(super) const SHRINK: Duration = Duration::from_millis(340);
/// How long the card a window grows out of takes to dissolve into it.
const DISSOLVE: Duration = Duration::from_millis(50);
/// How far through its way a window shrinking into its row starts fading onto the row.
const FADES_FROM: f32 = 0.55;
/// How far through its way a card's picture starts showing as the card grows out of its row,
/// and shows whole; and how soon it's gone as the card shrinks back.
const PICTURE_SHOWS: (f32, f32) = (0.3, 0.9);
const PICTURE_GOES: f32 = 0.25;
/// How quickly what flies glides in: half its way at a ninth of its time, nearly all of it at
/// two thirds, as the recording's flights go.
const GLIDE: f32 = 6.5;
/// How far round a sprite its stage reaches, for its shadow.
const MARGIN: f32 = 48.;

/// How far along what flies is `share` of the way through its time, from 0 to 1: quick off the
/// mark and gliding in, never past where it lands.
fn spring(share: f32) -> f32 {
    let at = |share: f32| 1. - (-GLIDE * share).exp();
    (at(share.clamp(0., 1.)) / at(1.)).min(1.)
}

/// How what flies goes along its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ease {
    /// Quick off the mark and gliding in ([`spring`]): a window growing or shrinking.
    Glide,
    /// Slowing evenly to a stop, nearly half its way at a sixth of its time and nine tenths at
    /// half of it: a card growing out of its row, or back, as the recording's does.
    Out,
}

impl Ease {
    /// How far along its way it is `share` of the way through its time, from 0 to 1.
    fn along(self, share: f32) -> f32 {
        match self {
            Ease::Glide => spring(share),
            Ease::Out => 1. - (1. - share.clamp(0., 1.)).powi(3),
        }
    }
}

/// What flies in an overlay: its look, from where it starts to where it lands, both in the
/// overlay, its corners as round as each has them; and how much of a card's picture shows at
/// each end.
#[derive(Clone)]
pub(super) struct Sprite {
    look: Look,
    from: Shape,
    to: Shape,
    origins: (Point<Pixels>, Point<Pixels>),
    length: Duration,
    /// What it starts under, dissolving as it comes in: the card a window grows out of, where it
    /// is.
    over: Option<(Look, Bounds<Pixels>)>,
    /// Whether it fades onto what it lands on over the end of its way: a window onto its row.
    fades: bool,
    /// When it took off: as it's first drawn.
    started: Option<Instant>,
    ease: Ease,
}

impl Sprite {
    /// `look` going from `from` to `to` over `length`, its corners as round as `corners` has
    /// them at each end.
    pub fn new(
        look: Look,
        (from, to): (Bounds<Pixels>, Bounds<Pixels>),
        corners: (f32, f32),
        length: Duration,
    ) -> Self {
        let shape = |at: Bounds<Pixels>, corners: f32| Shape {
            size: at.size,
            corners,
            picture: 1.,
        };
        Sprite {
            look,
            from: shape(from, corners.0),
            to: shape(to, corners.1),
            origins: (from.origin, to.origin),
            length,
            over: None,
            fades: false,
            started: None,
            ease: Ease::Glide,
        }
    }

    /// `look` holding still at `at`, its corners as round as `corners`.
    pub fn still(look: Look, at: Bounds<Pixels>, corners: f32) -> Self {
        Sprite::new(look, (at, at), (corners, corners), Duration::ZERO)
    }

    /// It, with as much of a card's picture showing as `picture` has at each end.
    pub fn picture(mut self, picture: (f32, f32)) -> Self {
        (self.from.picture, self.to.picture) = picture;
        self
    }

    /// It, coming in over `look` at `at`, which dissolves into it: a window over the card it
    /// grows out of.
    pub fn over(self, look: Look, at: Bounds<Pixels>) -> Self {
        Sprite {
            over: Some((look, at)),
            ..self
        }
    }

    /// It, going along its way as `ease` has it.
    pub fn eased(self, ease: Ease) -> Self {
        Sprite { ease, ..self }
    }

    /// It, fading onto what it lands on over the end of its way: a window shrinking into its row.
    pub fn landing(self) -> Self {
        Sprite {
            fades: true,
            ..self
        }
    }

    /// Where it is and how it's drawn `since` it took off, and whether it's still on its way.
    fn at(&self, since: Duration) -> (Point<Pixels>, Shape, bool) {
        let share = share(since, self.length);
        let eased = self.ease.along(share);
        let mix = |a: f32, b: f32| a + (b - a) * eased;
        let (from, to) = (&self.from, &self.to);
        let picture = if to.picture >= from.picture {
            let (starts, whole) = PICTURE_SHOWS;
            let shown = ((share - starts) / (whole - starts)).clamp(0., 1.);
            from.picture + (to.picture - from.picture) * shown
        } else {
            let gone = (share / PICTURE_GOES).clamp(0., 1.);
            from.picture + (to.picture - from.picture) * gone
        };
        let rect = lerp(
            Bounds::new(self.origins.0, from.size),
            Bounds::new(self.origins.1, to.size),
            eased,
        );
        let drawn = Shape {
            size: rect.size,
            corners: mix(from.corners, to.corners),
            picture,
        };
        let dissolving = self.over.is_some() && since < DISSOLVE;
        (rect.origin, drawn, share < 1. || dissolving)
    }

    /// How opaque it is `since` it took off: coming in over what it dissolves, and fading onto
    /// what it lands on over the end of its way.
    fn opacity(&self, since: Duration) -> f32 {
        let coming = if self.over.is_some() {
            share(since, DISSOLVE)
        } else {
            1.
        };
        let share = share(since, self.length);
        let landing = if self.fades && share > FADES_FROM {
            1. - (share - FADES_FROM) / (1. - FADES_FROM)
        } else {
            1.
        };
        coming * landing
    }
}

/// How far through `length` `since` is, from 0 to 1.
fn share(since: Duration, length: Duration) -> f32 {
    if length.is_zero() {
        return 1.;
    }
    (since.as_secs_f32() / length.as_secs_f32()).min(1.)
}

/// The rectangle `share` of the way from `from` to `to`.
fn lerp(from: Bounds<Pixels>, to: Bounds<Pixels>, share: f32) -> Bounds<Pixels> {
    let mix = |a: Pixels, b: Pixels| a + (b - a) * share;
    Bounds::new(
        point(
            mix(from.origin.x, to.origin.x),
            mix(from.origin.y, to.origin.y),
        ),
        gpui_kit::size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

/// What's done once a sprite has landed.
type Landed = Box<dyn FnOnce(&mut App)>;

/// The overlay's view: the sprite flying in it, and what's done once it's landed.
pub(super) struct Overlay {
    sprite: Sprite,
    landed: Option<Landed>,
}

impl Overlay {
    /// Where the sprite is now, in the overlay, and how it's drawn.
    fn now(&self, now: Instant) -> (Bounds<Pixels>, Shape) {
        let since = self.sprite.started.map_or(Duration::ZERO, |started| {
            now.saturating_duration_since(started)
        });
        let (origin, shape, _) = self.sprite.at(since);
        (Bounds::new(origin, shape.size), shape)
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let started = *self.sprite.started.get_or_insert(now);
        let since = now.saturating_duration_since(started);
        let (origin, shape, going) = self.sprite.at(since);
        if going {
            window.request_animation_frame();
        } else if let Some(landed) = self.landed.take() {
            cx.defer(move |cx| landed(cx));
        }
        let p = theme::palette(cx);
        let placed = |look: &Look, at: Point<Pixels>, shape: Shape| {
            div()
                .absolute()
                .left(at.x)
                .top(at.y)
                .child(look.drawn(shape, p))
        };
        let sprite = placed(&self.sprite.look, origin, shape).opacity(self.sprite.opacity(since));
        let over = (self.sprite.over.as_ref())
            .filter(|_| since < DISSOLVE)
            .map(|(look, at)| {
                let shape = Shape {
                    size: at.size,
                    corners: look::CARD_CORNERS,
                    picture: 1.,
                };
                placed(look, at.origin, shape).opacity(1. - share(since, DISSOLVE))
            });
        div()
            .size_full()
            .relative()
            .font_family(theme::fonts::interface(cx))
            .child(sprite)
            .children(over)
    }
}

/// An overlay up, and where it is on the screen.
#[derive(Clone)]
pub(super) struct Flight {
    overlay: WindowHandle<Overlay>,
    native: Retained<NSWindow>,
    mover: Mover,
    stage: Bounds<Pixels>,
    /// What makes it an overlay and shows it in front once the app is free of the update that
    /// opened it: never done if it closes first.
    setting_up: Rc<RefCell<Vec<Task<()>>>>,
}

impl Flight {
    /// An overlay over the app's windows at `stage` on the screen, `sprite` flying in it; none
    /// where it would have no `NSWindow`.
    pub fn open(stage: Bounds<Pixels>, sprite: Sprite, cx: &mut App) -> Option<Flight> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                stage.size,
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            inactive_frame_interval: None,
            ..crate::window_options::base()
        };
        let overlay = cx
            .open_window(options, |_, cx| {
                cx.new(|_| Overlay {
                    sprite,
                    landed: None,
                })
            })
            .ok()?;
        let native = overlay.update(cx, |_, window, _| crate::native::window::ns_window(window));
        let Some(native) = native.ok().flatten() else {
            let _ = overlay.update(cx, |_, window, _| window.remove_window());
            return None;
        };
        let styled = native.clone();
        let styling = cx.spawn(async move |_: &mut AsyncApp| screen::overlay(&styled));
        let mover = Mover::new(native.clone());
        mover.place(stage, cx);
        let shown = native.clone();
        let showing = cx.spawn(async move |_: &mut AsyncApp| screen::order_front(&shown));
        Some(Flight {
            overlay,
            native,
            mover,
            stage,
            setting_up: Rc::new(RefCell::new(vec![styling, showing])),
        })
    }

    /// Where it is on the screen.
    pub fn stage(&self) -> Bounds<Pixels> {
        self.stage
    }

    /// Flies `sprite` from now on, in place of what flew, doing `then` once it's landed: the
    /// frame it lands at drawn, its clock having started as it was first drawn.
    pub fn fly(&self, sprite: Sprite, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        let _ = self.overlay.update(cx, |overlay, _, cx| {
            overlay.sprite = sprite;
            overlay.landed = Some(Box::new(then));
            cx.notify();
        });
    }

    /// Does `then` once what flies now has landed, as [`Flight::fly`] does.
    pub fn then(&self, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        let _ = self.overlay.update(cx, |overlay, _, _| {
            overlay.landed = Some(Box::new(then));
        });
    }

    /// Where what flies is now, in the overlay, and how it's drawn: where it turns back from.
    pub fn now(&self, cx: &mut App) -> Option<(Bounds<Pixels>, Shape)> {
        let now = cx.background_executor().now();
        self.overlay
            .read_with(cx, |overlay, _| overlay.now(now))
            .ok()
    }

    /// The overlay goes to `origin` on the screen, the same size.
    pub fn move_to(&mut self, origin: Point<Pixels>, cx: &mut App) {
        if origin == self.stage.origin {
            return;
        }
        self.stage.origin = origin;
        self.mover.place(self.stage, cx);
    }

    /// Does `then` once what the overlay drew last is on the screen: what flies is seen.
    pub fn once_seen(&self, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        let overlay = self.overlay;
        cx.spawn(async move |cx: &mut AsyncApp| {
            let shown = cx.update(|cx| {
                overlay.update(cx, |_, window, _| gpui_macos::drawn_frame_shown(window))
            });
            if let Ok(Some(shown)) = shown {
                shown.await.ok();
            }
            cx.update(then);
        })
        .detach();
    }

    /// Takes the overlay off the screen now, and closes it.
    pub fn close(self, cx: &mut App) {
        self.setting_up.borrow_mut().clear();
        crate::native::window::dismiss(&self.native);
        let _ = self
            .overlay
            .update(cx, |_, window, _| window.remove_window());
    }
}

/// The stage that takes in `rects`, on the screen, with room round them for a shadow.
pub(super) fn stage_round(rects: &[Bounds<Pixels>]) -> Bounds<Pixels> {
    let mut all = rects.first().copied().unwrap_or_default();
    for rect in rects.iter().skip(1) {
        all = all.union(rect);
    }
    all.dilate(px(MARGIN))
}

#[cfg(test)]
mod tests;
