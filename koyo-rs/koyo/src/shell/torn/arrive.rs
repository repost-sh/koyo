//! A window torn off growing out of the card it was let go as, and shrinking back into its row
//! as what it holds comes back to the main window (`shell/flight.rs`).
//!
//! Let go where it's torn off, the card stays where it was let go; the window opens there unseen,
//! drawing as any window does, and its picture is taken (`pictures/window.rs`). The picture then
//! grows from the card, which fades under it, to where the window is, and the window shows in its
//! place and takes the keyboard.
//!
//! Brought back, from its row's ↰ or the main window's place for it, a window that holds nothing
//! else has its picture taken, which then stands over every window where the window was. The tab
//! or the project comes back to the main window under it, which closes the window, and the
//! picture shrinks into the row the main window lists it in, fading as it lands there; into the
//! main window itself, where no row is drawn.
//!
//! With motion reduced, or where a window has no `NSWindow`, the window opens, and what it holds
//! comes back, at once.

use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, App, Bounds, Context, Entity, Pixels, Point, Window};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;

use super::super::flight::card::Landing;
use super::super::flight::look::{CARD, WINDOW_CORNERS};
use super::super::flight::{Flight, GROW, Lights, Look, SHRINK, Sprite, stage_round};
use super::super::reorder::TabHand;
use super::super::sidebar::ROUNDED;
use super::super::{Shared, Shell, open_window, pictures};
use crate::model::Win;
use crate::native::screen;

/// How large a window's picture is as it starts growing out of its card, by the card's width: as
/// the recording has it, a little wider than the card, and the window's own shape.
const GROWS_FROM: f32 = 1.22;

/// Opens window `number`, torn off, at `placed` on its screen, drawing what it holds of `shared`:
/// grown out of `landing`, the card it was let go as, if there's one ([`grows_from`]); else at
/// once. If it can't open, what it held goes back to the main window. One that was given back
/// before it opened, what it held closed or brought back meanwhile, doesn't open, and its card
/// goes.
pub(in crate::shell) fn open_torn(
    shared: &Entity<Shared>,
    number: u64,
    placed: (gpui_kit::WindowBounds, Option<gpui_kit::DisplayId>),
    landing: Option<Landing>,
    cx: &mut App,
) {
    if shared.read(cx).workspace.torn_window(number).is_none() {
        if let Some(landing) = landing {
            landing.flight.close(cx);
        }
        return;
    }
    let unseen = landing.is_some();
    match open_window(shared.clone(), Win::Torn(number), placed, unseen, cx) {
        Ok(opened) => {
            if let Some(landing) = landing {
                grow(opened, landing, cx);
            }
        }
        Err(error) => {
            log::error!("couldn't open a window for the tab torn off: {error:#}");
            if let Some(landing) = landing {
                landing.flight.close(cx);
            }
            shared.update(cx, |shared, cx| {
                shared.workspace.forget_window(number);
                cx.notify();
            });
        }
    }
}

/// What a window torn off from `window`, the main one, grows out of: `landing`, the card it was
/// let go as, while `window` is seen and not full screen, where the window opens beside it on
/// the same screen and Space and so draws as it opens, which its picture needs. Else none, and
/// the card goes: the window opens at once.
pub(in crate::shell) fn grows_from(
    window: &Window,
    landing: Option<Landing>,
    cx: &mut App,
) -> Option<Landing> {
    let landing = landing?;
    if flies_over(window, cx) {
        return Some(landing);
    }
    landing.flight.close(cx);
    None
}

/// Whether a window's picture can fly over `window`: it's seen, so it draws, which its picture
/// needs; not full screen, in a Space of its own; and motion isn't reduced.
fn flies_over(window: &Window, cx: &App) -> bool {
    window.is_visible() && !window.is_fullscreen() && !cx.reduce_motion()
}

/// Has `opened`, open unseen, grow out of `landing` once its picture's taken, and show; at once
/// where no picture of it can be taken.
fn grow(opened: AnyWindowHandle, landing: Landing, cx: &mut App) {
    let _ = opened.update(cx, move |_, window, cx| {
        let Some(native) = crate::native::window::ns_window(window) else {
            landing.flight.close(cx);
            return window.activate_window();
        };
        let card = landing.flight.clone();
        let shown = native.clone();
        let taking = pictures::window::take(
            window,
            move |picture, window, cx| grown(window, (&shown, picture), landing, cx),
            cx,
        );
        if !taking {
            card.close(cx);
            show(window, &native);
        }
    });
}

/// `window`, open unseen in `native`, grown from where `landing` is to where it is, as
/// `picture` has it; then shown in its place with the keyboard.
fn grown(
    window: &mut Window,
    (native, picture): (&Retained<NSWindow>, CFRetained<CVPixelBuffer>),
    landing: Landing,
    cx: &mut App,
) {
    let Some(frame) = screen::frame(native) else {
        landing.flight.close(cx);
        return show(window, native);
    };
    let look = Look::Window {
        picture,
        size: frame.size,
        lights: lights(native),
    };
    let scale = (CARD.width * GROWS_FROM) / frame.size.width;
    let start = scaled(frame, landing.pointer, scale.min(1.));
    let stage = stage_round(&[landing.at, start, frame]);
    let local = |rect: Bounds<Pixels>| Bounds::new(rect.origin - stage.origin, rect.size);
    let corners = (WINDOW_CORNERS * scale.min(1.), WINDOW_CORNERS);
    let sprite = Sprite::new(look, (local(start), local(frame)), corners, GROW)
        .over(landing.look, local(landing.at));
    let Some(flight) = Flight::open(stage, sprite, cx) else {
        landing.flight.close(cx);
        return show(window, native);
    };
    let card = landing.flight;
    flight.once_seen(move |cx| card.close(cx), cx);
    let (handle, native, landed) = (window.window_handle(), native.clone(), flight.clone());
    let shown = move |cx: &mut App| {
        let _ = handle.update(cx, |_, window, _| show(window, &native));
        landed.close(cx);
    };
    flight.then(shown, cx);
}

/// `frame` scaled by `scale` about `pointer`, which stays where it is in it.
fn scaled(frame: Bounds<Pixels>, pointer: Point<Pixels>, scale: f32) -> Bounds<Pixels> {
    let origin = pointer + (frame.origin - pointer) * scale;
    let size = gpui_kit::size(frame.size.width * scale, frame.size.height * scale);
    Bounds::new(origin, size)
}

/// The traffic lights `native` shows: in colour while it's in front, in grey behind.
fn lights(native: &NSWindow) -> Lights {
    if !crate::native::traffic_lights::shown(native) {
        Lights::None
    } else if native.isKeyWindow() {
        Lights::Front
    } else {
        Lights::Behind
    }
}

/// Shows `window`, open unseen in `native`, as any window is, with the keyboard.
fn show(window: &mut Window, native: &NSWindow) {
    screen::seen(native);
    window.activate_window();
}

/// What comes back to the main window, and the row it comes back to: its list's hand, and its
/// key there.
pub(in crate::shell) struct ComingBack {
    pub hand: Rc<TabHand>,
    pub key: u64,
    /// Brings it back, on the main window's shell.
    pub back: Back,
}

/// What brings something back to the main window, on its shell.
pub(in crate::shell) type Back = Box<dyn FnOnce(&mut Shell, &mut Context<Shell>)>;

impl Shell {
    /// Brings back `coming` from the window torn off with `number`, which holds nothing else and
    /// closes with it, to this window, `window`, the main one: the window shrinks into its row
    /// here as it does, if motion isn't reduced and both windows are seen, neither full screen,
    /// on the same screen, as only a window that's seen draws, which its picture needs, and what
    /// flies between them is in one Space; else it comes back at once.
    pub(in crate::shell) fn come_back(
        &mut self,
        number: u64,
        coming: ComingBack,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let torn = self.shared.read(cx).window(Win::Torn(number));
        let main = window.window_handle();
        let screen = window.display(cx).map(|display| display.id());
        let flies = |torn: &Window, cx: &App| {
            flies_over(torn, cx) && torn.display(cx).map(|display| display.id()) == screen
        };
        let torn_seen = torn.and_then(|(torn, _)| {
            let seen = torn.update(cx, |_, torn, cx| flies(torn, cx)).ok()?;
            seen.then_some(torn)
        });
        let seen = torn_seen.filter(|_| flies_over(window, cx));
        let (Win::Main, Some(torn)) = (self.win, seen) else {
            return (coming.back)(self, cx);
        };
        let me = cx.entity();
        let coming = Rc::new(std::cell::RefCell::new(Some(coming)));
        let waiting = coming.clone();
        let taking = torn.update(cx, |_, window, cx| {
            let Some(native) = crate::native::window::ns_window(window) else {
                return false;
            };
            pictures::window::take(
                window,
                move |picture, _, cx| leave((&native, picture), (main, me), &waiting, cx),
                cx,
            )
        });
        if !matches!(taking, Ok(true)) {
            let now = coming.borrow_mut().take();
            if let Some(coming) = now {
                (coming.back)(self, cx);
            }
        }
    }
}

/// The window in `native`, its picture `picture` taken, standing over every window where it is
/// while what it holds comes back to the main window, `main`, whose shell is `me`; then shrinking
/// into the row it comes back to there.
fn leave(
    (native, picture): (&Retained<NSWindow>, CFRetained<CVPixelBuffer>),
    (main, me): (AnyWindowHandle, Entity<Shell>),
    coming: &Rc<std::cell::RefCell<Option<ComingBack>>>,
    cx: &mut App,
) {
    let Some(coming) = coming.borrow_mut().take() else {
        return;
    };
    let main_frame = main
        .update(cx, |_, window, _| crate::native::window::ns_window(window))
        .ok()
        .flatten()
        .and_then(|main| screen::frame(&main));
    let (Some(frame), Some(main_frame)) = (screen::frame(native), main_frame) else {
        me.update(cx, |shell, cx| (coming.back)(shell, cx));
        return;
    };
    let look = Look::Window {
        picture,
        size: frame.size,
        lights: lights(native),
    };
    let stage = stage_round(&[frame, main_frame]);
    let local = move |rect: Bounds<Pixels>| Bounds::new(rect.origin - stage.origin, rect.size);
    let still = Sprite::still(look.clone(), local(frame), WINDOW_CORNERS);
    let Some(flight) = Flight::open(stage, still, cx) else {
        me.update(cx, |shell, cx| (coming.back)(shell, cx));
        return;
    };
    let ComingBack { hand, key, back } = coming;
    let landed = flight.clone();
    flight.once_seen(
        move |cx| {
            hand.watch_for(key);
            me.update(cx, |shell, cx| back(shell, cx));
            let _ = main.update(cx, |_, window, _| {
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |window, cx| {
                        let row = (hand.watched()).and_then(|row| screen::bounds_of(window, row));
                        let to = local(row.unwrap_or(main_frame));
                        let corners = (WINDOW_CORNERS, ROUNDED);
                        let sprite = Sprite::new(look, (local(frame), to), corners, SHRINK);
                        let gone = landed.clone();
                        landed.fly(sprite.landing(), move |cx| gone.close(cx), cx);
                    });
                });
            });
        },
        cx,
    );
}
