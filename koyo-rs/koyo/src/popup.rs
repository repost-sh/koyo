//! The app's floating windows: menus and their panels (`menu.rs`), dialogs (`modal.rs`), the
//! theme picker (`picker.rs`), the sidebar's hover cards (`shell/sidebar/card.rs`) and the tab switcher's
//! panel (`shell/switcher.rs`). Each is a window over the window it belongs to, see-through
//! where it draws nothing and filled where it does with the floating card's solid colour
//! (`Palette::floating`), opened here, one of each kind up at a time, and they all float and go the same way:
//!
//! - It belongs to the window it floats over: GPUI makes it off the screen, and it's shown as that
//!   window's child ([`show`]), on that window's Space alone, in front of it and moving with it.
//!   It goes unseen while Koyo isn't the app in front. GPUI showed a pop-up panel as it made it,
//!   on every Space, so one left open went with the person to another desktop and stayed over
//!   whatever they did there, and one opened for a window on another desktop showed on theirs.
//! - A dialog takes the keyboard as it opens while Koyo is the app in front. One opened while
//!   it isn't, by an agent, a notification or a timer, never takes the keyboard from the app
//!   the person is in: it takes it once Koyo is in front again with the window it's over
//!   (`keys_on_return`).
//! - It goes on a press anywhere in the window it floats over, heard on the way down by a
//!   [`listener`] drawn in that window, whatever is over the spot; but not on the trigger it was
//!   opened from, which toggles it itself, whether or not the page still draws that trigger.
//! - It goes as that window comes to show something else ([`showing`]): another page, layout or
//!   tab, the sidebar folded; and as that window moves or is resized, which would leave it
//!   hanging away from what it belongs to. A dialog stays as the window changes what it shows:
//!   it's a task of its own.
//! - Unless it's a kept dialog, it goes once neither it nor the window it belongs to is the one in
//!   front: the person went to another window, another app or another Space.
//! - A held dialog, one whose view holds what the person would lose, goes only as its view
//!   closes it: a press in the window behind leaves it.
//! - Its edge is worked out again once its first frames are in, and a panel can fit what it holds
//!   as that changes, keeping the corner it opened from ([`fit`]).
//! - It's drawn again as the settings change, as the shell is: it's in the theme's colours.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher as _};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, DispatchPhase, ElementId, Global,
    IntoElement, MouseDownEvent, Pixels, Point, Render, Size, Styled as _, Subscription, Task,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    canvas,
};

/// How long after a window's activation changes the leaving rule looks, in ms: the window gaining
/// it hears so only after the one losing it, as when a click on a menu's row moves it from the
/// window behind to the menu.
const SETTLE: u64 = 80;

/// The kinds of floating window: one of each is up at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Menu,
    Dialog,
    Picker,
    Card,
    Switcher,
}

impl Kind {
    /// A dialog takes the keyboard, and stays as the window under it shows something else: it's a
    /// task of its own.
    fn is_task(self) -> bool {
        self == Kind::Dialog
    }

    /// The tab switcher's panel opens unseen: the switcher shows it ([`show`]) once ⌃ has been
    /// held a moment, and a ⌃⇥ let go sooner never shows one.
    fn opens_unseen(self) -> bool {
        self == Kind::Switcher
    }
}

/// What a floating window was opened from, a menu's trigger: an id, and where it was last drawn,
/// in the window it's in; a press there is the trigger's own.
#[derive(Clone)]
pub struct Source {
    pub id: ElementId,
    pub drawn: Rc<Cell<Bounds<Pixels>>>,
}

impl Source {
    /// A trigger called `id`, not drawn yet.
    pub fn new(id: impl Into<ElementId>) -> Source {
        Source {
            id: id.into(),
            drawn: Rc::default(),
        }
    }
}

/// A floating window to open.
pub struct Opening {
    pub kind: Kind,
    /// Where, on the screen.
    pub bounds: Bounds<Pixels>,
    /// What it stays through.
    pub stays: Stays,
    /// Whether it draws its own shape, a callout's arrow or corners rounder than the frame's,
    /// in a window without the frame macOS gives it (`native::window::borderless`).
    pub shaped: bool,
    pub source: Option<Source>,
}

/// What a floating window stays through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// Nothing: it goes as the person leaves it, and on a press in the window behind.
    Leaves,
    /// The person being away, a dialog they leave Koyo for and come back to: only unseen
    /// meanwhile. A press in the window behind still closes it.
    Kept,
    /// Both: a dialog whose view closes it itself, once what it holds may go.
    Held,
}

/// A floating window that's up.
struct Up {
    window: AnyWindowHandle,
    /// The window it floats over.
    over: AnyWindowHandle,
    /// Whether only its view closes it.
    held: bool,
    source: Option<Source>,
    /// Its watch on the settings, its own window and the window under it: held here, so they go
    /// as it does.
    _watching: Vec<Subscription>,
    /// The look, once activation settles, at whether the person has left it: the latest
    /// replaces the one before.
    settling: Option<Task<()>>,
    /// A dialog has the keys of the window it's over for as long as it's up.
    _keys: Option<crate::keyboard::DialogOver>,
    /// Whether it's a dialog that opened while Koyo wasn't the app in front and hasn't had the
    /// keyboard since (`keys_on_return`).
    awaits_keys: bool,
    /// Its window as `AppKit` has it, to take it off the screen the moment it's closed.
    #[cfg(target_os = "macos")]
    native: Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>,
    /// The window it floats over as `AppKit` has it, which it's shown as the child of.
    #[cfg(target_os = "macos")]
    over_native: Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>,
}

#[derive(Default)]
struct Popups {
    up: HashMap<Kind, Up>,
    /// What each window floating windows open over showed last, hashed.
    showing: HashMap<AnyWindowHandle, u64>,
}

impl Global for Popups {}

/// What a floating window of `kind` over `parent` opens with, at `bounds` on its screen: no title
/// bar, not moved or resized, and off the screen without the keyboard. GPUI shows a window and
/// gives it the keyboard as it makes it, before it can be the child of the window it belongs to:
/// [`show`] puts it on the screen, and a dialog takes the keyboard as [`open`] says.
fn options(bounds: Bounds<Pixels>, parent: &Window, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: parent.display(cx).map(|display| display.id()),
        ..crate::window_options::base()
    }
}

/// Opens the floating window `build` makes over `parent`, as `opening` says, after closing the one
/// of its kind that's up.
pub fn open<V: Render>(
    opening: Opening,
    parent: &mut Window,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> Option<WindowHandle<V>> {
    let Opening {
        kind,
        bounds,
        stays,
        shaped,
        source,
    } = opening;
    close(kind, cx);
    let options = options(bounds, parent, cx);
    let over = parent.window_handle();
    let away = kind.is_task() && !in_front(cx);
    let mut watching = Vec::new();
    let opened = cx.open_window(options, |window, cx| {
        #[cfg(target_os = "macos")]
        crate::native::window::float_on_its_space(window);
        #[cfg(target_os = "macos")]
        if shaped {
            crate::native::window::borderless(window, cx);
        }
        crate::keyboard::opened_over(window, over);
        cx.new(|cx| {
            watching.push(crate::settings::observe(cx));
            let popup = window.window_handle();
            if stays == Stays::Leaves {
                let left = move |_: &mut V, _: &mut Window, cx: &mut Context<V>| {
                    settle(kind, popup, over, cx);
                };
                watching.push(cx.observe_window_activation(parent, left));
                watching.push(cx.observe_window_activation(window, left));
                let opened_over = parent.bounds();
                watching.push(cx.observe_window_bounds(parent, move |_, parent, cx| {
                    if parent.bounds() != opened_over {
                        close_if_up(kind, popup, cx);
                    }
                }));
            }
            if away {
                watching.push(cx.observe_window_activation(parent, move |_, over, cx| {
                    keys_on_return(popup, over.is_window_active(), false, cx);
                }));
                watching.push(cx.observe_window_activation(window, move |_, popup_window, cx| {
                    keys_on_return(popup, false, popup_window.is_window_active(), cx);
                }));
            }
            build(window, cx)
        })
    });
    let handle = opened.ok()?;
    let up = Up {
        window: handle.into(),
        over,
        held: stays == Stays::Held,
        source,
        _watching: watching,
        settling: None,
        _keys: kind.is_task().then(|| crate::keyboard::DialogOver::new(over)),
        awaits_keys: away,
        #[cfg(target_os = "macos")]
        native: (handle.update(cx, |_, window, _| crate::native::window::ns_window(window)))
            .ok()
            .flatten(),
        #[cfg(target_os = "macos")]
        over_native: crate::native::window::ns_window(parent),
    };
    cx.default_global::<Popups>().up.insert(kind, up);
    if !kind.opens_unseen() {
        (handle.update(cx, |_, window, cx| show(window, cx))).ok();
    }
    if kind.is_task() && !away {
        give_keys(handle.into(), cx);
    }
    Some(handle)
}

/// Shows the floating `window`, opened off the screen, as the child of the window it floats over,
/// without giving it the keyboard; off macOS, where GPUI can only show a window by giving it the
/// keyboard, with it. Its edge is worked out again from here, once it's seen.
pub fn show(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if let Some(over) = native_over(window.window_handle(), cx) {
        crate::native::window::show(window, &over);
    }
    #[cfg(not(target_os = "macos"))]
    window.activate_window();
    refresh_edge(window.window_handle(), cx);
}

/// The window the floating `window` floats over, as `AppKit` has it, if `window` is up.
#[cfg(target_os = "macos")]
fn native_over(
    window: AnyWindowHandle,
    cx: &App,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    let popups = cx.try_global::<Popups>()?;
    let up = popups.up.values().find(|up| up.window == window)?;
    up.over_native.clone()
}

/// Whether Koyo is the app in front, the one the person's keyboard goes to, as `AppKit` says; a
/// test's app is in front while one of its windows is.
#[cfg(all(target_os = "macos", not(test)))]
fn in_front(_: &App) -> bool {
    crate::native::window::app_in_front()
}

#[cfg(any(not(target_os = "macos"), test))]
fn in_front(cx: &App) -> bool {
    cx.active_window().is_some()
}

/// Gives the dialog `popup` the keyboard, once the update asking for it is done: the window it
/// takes the keyboard from may be the one being updated.
fn give_keys(popup: AnyWindowHandle, cx: &mut App) {
    cx.defer(move |cx| {
        (popup.update(cx, |_, window, _| window.activate_window())).ok();
    });
}

/// The dialog `popup`, opened while Koyo wasn't the app in front, as the window it's over or its
/// own window comes and goes from the front: it takes the keyboard once Koyo is in front with the
/// window it's over the one in front (`over_active`), and from the moment it has the keyboard,
/// by that or by the person pressing in it (`has_keys`), it's a dialog like any other, and the
/// person can go to the window behind it.
fn keys_on_return(popup: AnyWindowHandle, over_active: bool, has_keys: bool, cx: &mut App) {
    let awaits = |up: &&mut Up| up.window == popup && up.awaits_keys;
    let takes_keys = !has_keys && over_active && in_front(cx);
    let Some(up) = (cx.default_global::<Popups>().up.get_mut(&Kind::Dialog)).filter(awaits) else {
        return;
    };
    if has_keys || takes_keys {
        up.awaits_keys = false;
    }
    if takes_keys {
        give_keys(popup, cx);
    }
}

/// The window of the floating window of `kind` that's up, if one is.
pub fn window(kind: Kind, cx: &App) -> Option<AnyWindowHandle> {
    Some(cx.try_global::<Popups>()?.up.get(&kind)?.window)
}

/// The view the floating window of `kind` that's up holds, if one is and it's a `V`.
pub fn root<V: Render>(kind: Kind, cx: &App) -> Option<&V> {
    window(kind, cx)?.downcast::<V>()?.read(cx).ok()
}

/// What the floating window of `kind` that's up was opened from, if one is and it says.
pub fn opened_from(kind: Kind, cx: &App) -> Option<ElementId> {
    let up = cx.try_global::<Popups>()?.up.get(&kind)?;
    Some(up.source.as_ref()?.id.clone())
}

/// Closes the floating window of `kind` that's up, if one is. Its window goes once nothing is in
/// it: what asks may be in that very window, as when it hears it's no longer the one in front,
/// and a window can't be reached from inside.
pub fn close(kind: Kind, cx: &mut App) {
    let Some(up) = cx.default_global::<Popups>().up.remove(&kind) else {
        return;
    };
    #[cfg(target_os = "macos")]
    if let Some(native) = &up.native {
        crate::native::window::dismiss(native);
    }
    cx.defer(move |cx| {
        (up.window)
            .update(cx, |_, window, _| window.remove_window())
            .ok();
    });
}

/// Closes `popup` if it's still the floating window of `kind` that's up.
fn close_if_up(kind: Kind, popup: AnyWindowHandle, cx: &mut App) {
    if window(kind, cx) == Some(popup) {
        close(kind, cx);
    }
}

/// Closes `window`, a floating window, from inside it, forgetting it if it's the one of its kind
/// that's up: another may have opened since, and that one stays known.
pub fn close_from_inside(window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.default_global::<Popups>()
        .up
        .retain(|_, up| up.window != handle);
    #[cfg(target_os = "macos")]
    if let Some(native) = crate::native::window::ns_window(window) {
        crate::native::window::dismiss(&native);
    }
    window.remove_window();
}

/// Hears every press in the window it's drawn in for [`pressed`], on the way down and whatever is
/// over the spot (a text field, a part that keeps the pointer to itself): drawn last in the
/// window's root, taking no room.
pub fn listener() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, (), window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    pressed(window.window_handle(), event.position, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// A press at `position` in the window `over`: every floating window over it goes, but one whose
/// trigger was pressed, which the trigger toggles, and a held dialog.
pub fn pressed(over: AnyWindowHandle, position: Point<Pixels>, cx: &mut App) {
    let on_trigger =
        |up: &Up| (up.source.as_ref()).is_some_and(|source| source.drawn.get().contains(&position));
    close_over(over, |_, up| !up.held && !on_trigger(up), cx);
}

/// The window `over` shows `what` now: if that's changed since it last said, the floating windows
/// over it go, but a dialog. It's noted only when it changed: a write to what's up draws again
/// every view that reads it, as a menu's trigger does.
pub fn showing(over: AnyWindowHandle, what: &impl Hash, cx: &mut App) {
    let mut hasher = DefaultHasher::new();
    what.hash(&mut hasher);
    let now = hasher.finish();
    let before = (cx.try_global::<Popups>()).and_then(|popups| popups.showing.get(&over).copied());
    if before == Some(now) {
        return;
    }
    cx.default_global::<Popups>().showing.insert(over, now);
    if before.is_some() {
        close_over(over, |kind, _| !kind.is_task(), cx);
    }
}

/// Closes the floating windows over `over` that `closes` says go.
fn close_over(over: AnyWindowHandle, closes: impl Fn(Kind, &Up) -> bool, cx: &mut App) {
    let Some(popups) = cx.try_global::<Popups>() else {
        return;
    };
    let going: Vec<Kind> = (popups.up.iter())
        .filter(|(kind, up)| up.over == over && closes(**kind, up))
        .map(|(kind, _)| *kind)
        .collect();
    for kind in going {
        close(kind, cx);
    }
}

/// Closes `popup`, of `kind`, if, once activation has settled, neither it nor the window `over`
/// it is the one in front.
fn settle(kind: Kind, popup: AnyWindowHandle, over: AnyWindowHandle, cx: &mut App) {
    let look = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(SETTLE))
            .await;
        cx.update(|cx| {
            let in_front = |window: AnyWindowHandle, cx: &mut App| {
                (window.update(cx, |_, window, _| window.is_window_active())).unwrap_or(false)
            };
            if !in_front(popup, cx) && !in_front(over, cx) {
                close_if_up(kind, popup, cx);
            }
        });
    });
    let up = cx.default_global::<Popups>().up.get_mut(&kind);
    if let Some(up) = up.filter(|up| up.window == popup) {
        up.settling = Some(look);
    }
}

/// The corner a floating window opened from, which it keeps as it fits what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corner {
    pub top: bool,
    pub left: bool,
}

/// Fits the floating `window` to `extent`, keeping `corner` where it is.
pub fn fit(window: &mut Window, extent: Size<Pixels>, corner: Corner, cx: &mut App) {
    let now = window.bounds().size;
    let close = |a: Pixels, b: Pixels| (a - b).abs() < gpui_kit::px(0.5);
    if close(now.width, extent.width) && close(now.height, extent.height) {
        return;
    }
    #[cfg(target_os = "macos")]
    if crate::native::window::fit(window, extent, corner, cx) {
        return;
    }
    let _ = (corner, cx);
    window.resize(extent);
}

/// Makes the floating `window` `height` high, its top staying where it is, as a list under a
/// field grows and shrinks.
pub fn fit_height(height: f32, window: &mut Window, cx: &mut App) {
    let extent = gpui_kit::size(window.bounds().size.width, gpui_kit::px(height));
    let corner = Corner {
        top: true,
        left: true,
    };
    fit(window, extent, corner, cx);
}

/// Has a window just opened drawn with its edge as it looks once drawn, not as its first frame
/// left it (`native::window::refresh_edge`); off macOS there's nothing to do.
pub fn refresh_edge(window: AnyWindowHandle, cx: &mut App) {
    #[cfg(target_os = "macos")]
    crate::native::window::refresh_edge(window, cx);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, cx);
}

#[cfg(test)]
mod tests;
