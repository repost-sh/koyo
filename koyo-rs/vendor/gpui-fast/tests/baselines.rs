//! Koyo: text says where its first line's baseline is as it's laid out, so what's aligned by
//! baselines (`items_baseline`) stands on one line whatever its size (`taffy::Measured`).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    AppContext as _, Context, IntoElement, NoopTextSystem, ParentElement as _, Pixels, Render,
    Styled as _, StyledText, TestAppContext, TestDispatcher, TextLayout, Window, WindowHandle, div,
    font, px,
};

/// Two texts beside each other in a row aligned by baselines, the first in a box `width` wide, each
/// in a size and a line height of its own, which keep their layouts for the test to read.
struct Beside {
    width: Pixels,
    sizes: [(Pixels, Pixels); 2],
    says: [&'static str; 2],
    layouts: Rc<RefCell<Vec<TextLayout>>>,
}

impl Render for Beside {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let texts = self.says.map(StyledText::new);
        *self.layouts.borrow_mut() = texts.iter().map(|text| text.layout().clone()).collect();
        let [first, second] = texts;
        let [(size, line), (other_size, other_line)] = self.sizes;
        div()
            .flex()
            .items_baseline()
            .child(div().w(self.width).text_size(size).line_height(line).child(first))
            .child(div().text_size(other_size).line_height(other_line).child(second))
    }
}

fn shown(view: Beside) -> (WindowHandle<Beside>, TestAppContext) {
    let mut cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        Arc::new(NoopTextSystem),
    );
    let window = cx.add_window(move |_, _| view);
    draw(window, &mut cx);
    (window, cx)
}

fn draw(window: WindowHandle<Beside>, cx: &mut TestAppContext) {
    cx.update_window(window.into(), |_, window, cx| {
        window.draw(cx).clear(cx);
    })
    .unwrap();
}

/// How far down the window each text's first line stands, and how tall the first text is.
fn stand(window: WindowHandle<Beside>, cx: &mut TestAppContext) -> ([f32; 2], f32) {
    window
        .update(cx, |view, window, _| {
            let layouts = view.layouts.borrow();
            let text_system = window.text_system();
            let id = text_system.resolve_font(&font(".SystemUIFont"));
            let at = |ix: usize| {
                let (size, line) = view.sizes[ix];
                let down = text_system.baseline_offset(id, size, line);
                f32::from(layouts[ix].bounds().top() + down)
            };
            ([at(0), at(1)], f32::from(layouts[0].bounds().size.height))
        })
        .unwrap()
}

/// Whether two texts stand on one line, as near as the pixels of a screen twice as dense let them.
fn level([first, second]: [f32; 2]) -> bool {
    (first - second).abs() <= 0.5
}

#[test]
fn texts_of_two_sizes_stand_on_one_line() {
    let (window, mut cx) = shown(Beside {
        width: px(200.),
        sizes: [(px(34.), px(60.)), (px(12.), px(16.))],
        says: ["50%", "1 of 3"],
        layouts: Rc::default(),
    });
    let (stand, _) = stand(window, &mut cx);
    assert!(level(stand), "{stand:?}");
}

#[test]
fn text_stands_on_the_first_line_of_text_that_wraps() {
    let (window, mut cx) = shown(Beside {
        width: px(60.),
        sizes: [(px(17.), px(22.)), (px(13.), px(18.))],
        says: ["one two three four", "2/2"],
        layouts: Rc::default(),
    });
    let (stand, height) = stand(window, &mut cx);
    assert!(height > 22., "the first wraps: {height}");
    assert!(level(stand), "{stand:?}");
}

/// A node that measures the same is left as it was laid out, but not where its baseline moved.
#[test]
fn text_whose_baseline_moves_and_size_does_not_is_laid_out_again() {
    let (small, large) = (px(20.1), px(21.6));
    let (window, mut cx) = shown(Beside {
        width: px(200.),
        sizes: [(px(4.), px(80.)), (small, px(20.))],
        says: ["a", "b"],
        layouts: Rc::default(),
    });
    let top = |window: WindowHandle<Beside>, cx: &mut TestAppContext| {
        window.update(cx, |view, _, _| view.layouts.borrow()[1].bounds()).unwrap()
    };
    let before = top(window, &mut cx);
    window
        .update(&mut cx, |view, _, cx| {
            view.sizes[1].0 = large;
            cx.notify();
        })
        .unwrap();
    draw(window, &mut cx);
    let after = top(window, &mut cx);
    assert_eq!(before.size, after.size, "it measures the same");
    let (stand, _) = stand(window, &mut cx);
    assert!(level(stand), "{stand:?}");
}
