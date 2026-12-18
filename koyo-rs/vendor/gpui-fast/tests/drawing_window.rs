//! Koyo: an entity drawn in another window than the one it was made in hears its focus, and the
//! activation of the window drawing it, there; a window's own focus listener hears only that
//! window.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, TestAppContext, Window, WindowHandle,
    div,
};

/// What a field heard, counted.
#[derive(Default)]
struct Heard {
    focused: Cell<usize>,
    blurred: Cell<usize>,
    activated: Cell<usize>,
}

/// A view that takes the keyboard, made in one window and drawn in another.
struct Field {
    focus: FocusHandle,
    _hearing: Vec<Subscription>,
}

impl Field {
    fn new(heard: Rc<Heard>, cx: &mut Context<Self>) -> Field {
        let focus = cx.focus_handle();
        let (on_focus, on_blur, on_active) = (heard.clone(), heard.clone(), heard);
        let _hearing = vec![
            cx.on_focus(&focus, move |_, _, _| {
                on_focus.focused.set(on_focus.focused.get() + 1)
            }),
            cx.on_blur(&focus, move |_, _, _| {
                on_blur.blurred.set(on_blur.blurred.get() + 1)
            }),
            cx.observe_drawing_window_activation(move |_, window, _| {
                if window.is_window_active() {
                    on_active.activated.set(on_active.activated.get() + 1);
                }
            }),
        ];
        Field { focus, _hearing }
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

/// A window's root, which draws the field while it holds it.
struct Holder(Option<Entity<Field>>);

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.clone())
    }
}

/// Has `window` hold `field`, or nothing, and draws it.
fn hold(window: WindowHandle<Holder>, field: Option<&Entity<Field>>, cx: &mut TestAppContext) {
    let field = field.cloned();
    window
        .update(cx, |holder, _, cx| {
            holder.0 = field;
            cx.notify();
        })
        .unwrap();
    cx.update(|_| {});
}

#[gpui::test]
fn a_field_moved_to_another_window_hears_its_focus_and_that_windows_activation(
    cx: &mut TestAppContext,
) {
    let heard = Rc::new(Heard::default());
    let first = cx.add_window(|_, _| Holder(None));
    let field = first
        .update(cx, |_, _, cx| cx.new(|cx| Field::new(heard.clone(), cx)))
        .unwrap();
    hold(first, Some(&field), cx);
    let second = cx.add_window(|_, _| Holder(None));
    hold(first, None, cx);
    hold(second, Some(&field), cx);
    let focus = field.read_with(cx, |field, _| field.focus.clone());
    second
        .update(cx, |_, window, cx| {
            window.activate_window();
            window.focus(&focus, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(heard.focused.get(), 1, "focused in the window drawing it");
    assert!(
        heard.activated.get() > 0,
        "the window drawing it came in front"
    );
    let activated = heard.activated.get();
    first
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        heard.activated.get(),
        activated,
        "not the window it was made in"
    );
    assert_eq!(heard.blurred.get(), 1, "its window went to the back");
}

#[gpui::test]
fn a_windows_own_focus_listener_hears_only_that_window(cx: &mut TestAppContext) {
    let heard = Rc::new(Cell::new(0));
    let first = cx.add_window(|_, _| Holder(None));
    let second = cx.add_window(|_, _| Holder(None));
    let field = second
        .update(cx, |_, _, cx| cx.new(|cx| Field::new(Rc::default(), cx)))
        .unwrap();
    hold(second, Some(&field), cx);
    let focus = field.read_with(cx, |field, _| field.focus.clone());
    let _listening = first
        .update(cx, |_, window, cx| {
            let heard = heard.clone();
            window.on_focus_in(&focus, cx, move |_, _| heard.set(heard.get() + 1))
        })
        .unwrap();
    second
        .update(cx, |_, window, cx| {
            window.activate_window();
            window.focus(&focus, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(heard.get(), 0, "its focus came in the other window");
}
