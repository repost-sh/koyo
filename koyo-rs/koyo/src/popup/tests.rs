//! How the floating windows go, on test windows: a press in the window they float over, but on a
//! menu's own trigger; that window showing something else, but for a dialog, or moving; one of a
//! kind opening over another; leaving, but for a kept dialog, and not on moving into it; a key a
//! menu has no use for; a panel fitting what it holds; and a dialog taking the keyboard only
//! while Koyo is in front.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Context, InteractiveElement as _, IntoElement, Modifiers,
    ParentElement as _, Pixels, Render, Size, TestAppContext, VisualTestContext, Window, div,
    point, px, size,
};

use super::*;
use crate::menu::{MenuBody, PADDING, Trigger};
use crate::test_support::{Blank, in_window};

/// A menu's panel as big as it's told, which hears Down.
struct Sized(Size<Pixels>);

impl Render for Sized {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl MenuBody for Sized {
    fn hears(&mut self, key: &str, _: &mut Context<Self>) -> bool {
        key == "down"
    }

    fn extent(&self, _: &Window, _: &App) -> Size<Pixels> {
        self.0
    }
}

/// A window whose whole page keeps the pointer to itself, as a text field or a native view does,
/// with the listener drawn over it.
struct Occluded;

impl Render for Occluded {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(div().id("page").size_full().occlude())
            .child(listener())
    }
}

/// A window to float over, made after the app.
fn behind(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(crate::test_support::init);
    in_window(size(px(800.), px(600.)), cx, |_, cx| cx.new(|_| Blank)).0
}

/// A floating window of `kind` over `over`.
fn float(
    kind: Kind,
    source: Option<Source>,
    stays: Stays,
    over: AnyWindowHandle,
    cx: &mut TestAppContext,
) -> AnyWindowHandle {
    let opening = Opening {
        kind,
        bounds: Bounds::new(point(px(100.), px(100.)), size(px(200.), px(100.))),
        stays,
        shaped: false,
        source,
    };
    let opened = cx.update_window(over, |_, window, cx| {
        open(opening, window, cx, |_, _| Blank).map(AnyWindowHandle::from)
    });
    let floating = opened.unwrap().unwrap();
    cx.run_until_parked();
    floating
}

/// Whether `window` is still up, once what was asked of it is done.
fn up(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    cx.windows().contains(&window)
}

/// Makes `window` the one in front, as the person going to it does.
fn activate(window: AnyWindowHandle, cx: &mut TestAppContext) {
    (cx.update_window(window, |_, window, _| window.activate_window())).unwrap();
    cx.run_until_parked();
}

/// Whether `window` is the one in front, with the keyboard.
fn active(window: AnyWindowHandle, cx: &mut TestAppContext) -> bool {
    (cx.update_window(window, |_, window, _| window.is_window_active())).unwrap()
}

#[gpui_kit::test]
fn gpui_neither_shows_a_floating_window_nor_gives_it_the_keyboard_as_it_makes_it(
    cx: &mut TestAppContext,
) {
    let over = behind(cx);
    let opened = cx.update_window(over, |_, window, cx| {
        let options = options(Bounds::default(), window, cx);
        (options.show, options.focus)
    });
    assert_eq!(opened.unwrap(), (false, false));
}

#[gpui_kit::test]
fn a_dialog_opened_with_koyo_in_front_takes_the_keyboard_and_lets_the_person_go_behind_it(
    cx: &mut TestAppContext,
) {
    let over = behind(cx);
    activate(over, cx);
    let menu = float(Kind::Menu, None, Stays::Leaves, over, cx);
    assert!(active(over, cx) && !active(menu, cx));
    let dialog = float(Kind::Dialog, None, Stays::Held, over, cx);
    assert!(active(dialog, cx));
    activate(over, cx);
    assert!(active(over, cx) && !active(dialog, cx));
}

#[gpui_kit::test]
fn a_dialog_opened_while_koyo_is_away_takes_the_keyboard_only_back_in_front_with_its_window(
    cx: &mut TestAppContext,
) {
    let over = behind(cx);
    let (elsewhere, _) = in_window(size(px(400.), px(300.)), cx, |_, cx| cx.new(|_| Blank));
    activate(over, cx);
    VisualTestContext::from_window(over, cx).deactivate_window();
    let dialog = float(Kind::Dialog, None, Stays::Held, over, cx);
    assert!(!active(dialog, cx));
    activate(elsewhere, cx);
    assert!(!active(dialog, cx));
    activate(over, cx);
    assert!(active(dialog, cx));
}

#[gpui_kit::test]
fn a_press_in_the_window_puts_away_what_floats_over_it_but_on_a_menus_trigger(
    cx: &mut TestAppContext,
) {
    let over = behind(cx);
    let trigger = Bounds::new(point(px(10.), px(10.)), size(px(20.), px(20.)));
    let source = Source::new("trigger");
    source.drawn.set(trigger);
    let menu = float(Kind::Menu, Some(source), Stays::Leaves, over, cx);
    let dialog = float(Kind::Dialog, None, Stays::Leaves, over, cx);
    cx.update(|cx| pressed(over, point(px(15.), px(15.)), cx));
    assert!(up(menu, cx));
    assert!(!up(dialog, cx));
    cx.update(|cx| pressed(over, point(px(400.), px(300.)), cx));
    assert!(!up(menu, cx));
}

#[gpui_kit::test]
fn the_listener_hears_a_press_on_what_keeps_the_pointer_to_itself(cx: &mut TestAppContext) {
    cx.update(crate::test_support::init);
    let (over, _) = in_window(size(px(800.), px(600.)), cx, |_, cx| cx.new(|_| Occluded));
    let menu = float(Kind::Menu, None, Stays::Leaves, over, cx);
    let page = &mut VisualTestContext::from_window(over, cx);
    page.simulate_click(point(px(400.), px(300.)), Modifiers::none());
    assert!(!up(menu, cx));
}

#[gpui_kit::test]
fn the_window_showing_something_else_puts_away_a_menu_and_a_card_but_not_a_dialog(
    cx: &mut TestAppContext,
) {
    let over = behind(cx);
    cx.update(|cx| showing(over, &"a page", cx));
    let menu = float(Kind::Menu, None, Stays::Leaves, over, cx);
    let card = float(Kind::Card, None, Stays::Leaves, over, cx);
    let dialog = float(Kind::Dialog, None, Stays::Leaves, over, cx);
    cx.update(|cx| showing(over, &"a page", cx));
    assert!(up(menu, cx));
    cx.update(|cx| showing(over, &"another page", cx));
    assert!(!up(menu, cx));
    assert!(!up(card, cx));
    assert!(up(dialog, cx));
}

#[gpui_kit::test]
fn the_window_moving_or_resized_puts_away_what_floats_over_it(cx: &mut TestAppContext) {
    let over = behind(cx);
    let menu = float(Kind::Menu, None, Stays::Leaves, over, cx);
    cx.simulate_window_resize(over, size(px(900.), px(600.)));
    assert!(!up(menu, cx));
}

#[gpui_kit::test]
fn one_of_a_kind_opening_puts_the_last_away(cx: &mut TestAppContext) {
    let over = behind(cx);
    let first = float(Kind::Menu, None, Stays::Leaves, over, cx);
    let second = float(Kind::Menu, None, Stays::Leaves, over, cx);
    assert!(!up(first, cx));
    assert!(up(second, cx));
    assert_eq!(cx.read(|cx| window(Kind::Menu, cx)), Some(second));
}

#[gpui_kit::test]
fn leaving_puts_away_all_but_a_kept_dialog(cx: &mut TestAppContext) {
    let over = behind(cx);
    (cx.update_window(over, |_, window, _| window.activate_window())).unwrap();
    let menu = float(Kind::Menu, None, Stays::Leaves, over, cx);
    let kept = float(Kind::Dialog, None, Stays::Kept, over, cx);
    let (elsewhere, _) = in_window(size(px(400.), px(300.)), cx, |_, cx| cx.new(|_| Blank));
    (cx.update_window(elsewhere, |_, window, _| window.activate_window())).unwrap();
    cx.executor()
        .advance_clock(Duration::from_millis(2 * SETTLE));
    assert!(!up(menu, cx));
    assert!(up(kept, cx));
}

#[gpui_kit::test]
fn the_person_moving_into_a_floating_window_keeps_it_up(cx: &mut TestAppContext) {
    let over = behind(cx);
    (cx.update_window(over, |_, window, _| window.activate_window())).unwrap();
    let dialog = float(Kind::Dialog, None, Stays::Leaves, over, cx);
    (cx.update_window(dialog, |_, window, _| window.activate_window())).unwrap();
    cx.executor()
        .advance_clock(Duration::from_millis(2 * SETTLE));
    assert!(up(dialog, cx));
}

#[gpui_kit::test]
fn a_key_a_menu_has_no_use_for_puts_it_away(cx: &mut TestAppContext) {
    let over = behind(cx);
    let trigger = Trigger::new("panel");
    let body = cx.new(|_| Sized(size(px(200.), px(100.))));
    (cx.update_window(over, |_, window, cx| {
        trigger.toggle_panel(|_| body, window, cx);
    }))
    .unwrap();
    cx.run_until_parked();
    let menu = cx.read(|cx| window(Kind::Menu, cx)).unwrap();
    cx.simulate_keystrokes(over, "down");
    assert!(up(menu, cx));
    cx.simulate_keystrokes(over, "cmd-,");
    assert!(!up(menu, cx));
}

#[gpui_kit::test]
fn a_panel_fits_what_it_holds_as_that_changes(cx: &mut TestAppContext) {
    let over = behind(cx);
    let trigger = Trigger::new("panel");
    let body = cx.new(|_| Sized(size(px(200.), px(100.))));
    let shown = body.clone();
    (cx.update_window(over, |_, window, cx| {
        trigger.toggle_panel(|_| shown, window, cx);
    }))
    .unwrap();
    cx.run_until_parked();
    let menu = cx.read(|cx| window(Kind::Menu, cx)).unwrap();
    body.update(cx, |body, cx| {
        body.0 = size(px(200.), px(180.));
        cx.notify();
    });
    cx.run_until_parked();
    let fitted = cx.update_window(menu, |_, window, _| window.bounds().size);
    let padded = size(px(200. + 2. * PADDING), px(180. + 2. * PADDING));
    assert_eq!(fitted.unwrap(), padded);
}
