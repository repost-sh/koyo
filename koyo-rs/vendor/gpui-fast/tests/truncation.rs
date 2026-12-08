//! Koyo: text truncated in a box with no room even for its ellipsis is left out, as the ellipsis
//! alone would overflow the box and be clipped to a stray dot or two (`fast::truncation::fit`).

use std::{cell::RefCell, rc::Rc, sync::Arc};

use gpui::{
    AppContext as _, Context, Div, IntoElement, NoopTextSystem, ParentElement as _, Render,
    Styled as _, StyledText, TestAppContext, TestDispatcher, TextLayout, Window, div, px,
};

/// What the sidebar cuts short beside a branch's name.
const TEXT: &str = "checkout";

/// A box narrower than an ellipsis, which the no-op text system sets 0.6 em, 9.6 px, wide.
const NARROW: f32 = 5.;

/// [`TEXT`] in a box [`NARROW`] wide, truncated as `overflow` styles the box, which keeps its
/// layout for the test to read.
struct Truncated {
    overflow: fn(Div) -> Div,
    layout: Rc<RefCell<Option<TextLayout>>>,
}

impl Render for Truncated {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = StyledText::new(TEXT);
        *self.layout.borrow_mut() = Some(text.layout().clone());
        (self.overflow)(div().w(px(NARROW))).child(text)
    }
}

/// The text [`TEXT`] is truncated to in a box [`NARROW`] wide that `overflow` styles.
fn truncated(overflow: fn(Div) -> Div) -> String {
    let mut cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        Arc::new(NoopTextSystem),
    );
    let window = cx.add_window(move |_, _| Truncated {
        overflow,
        layout: Rc::default(),
    });
    cx.update_window(window.into(), |_, window, cx| {
        window.draw(cx).clear(cx);
    })
    .unwrap();
    window
        .update(&mut cx, |view, _, _| {
            view.layout.borrow().as_ref().unwrap().text()
        })
        .unwrap()
}

/// However it is truncated, text in a box with no room for the ellipsis alone shows none of
/// itself, rather than the ellipsis the box clips.
#[test]
fn text_in_a_box_narrower_than_its_ellipsis_is_left_out() {
    let rows: [(&str, fn(Div) -> Div); 4] = [
        ("from the end", Div::truncate),
        ("from the start", |this| {
            this.overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
        }),
        ("in the middle", |this| {
            this.overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_middle()
        }),
        ("on two lines", |this| this.text_ellipsis().line_clamp(2)),
    ];
    let shown = rows.map(|(overflow, style)| (overflow, truncated(style)));
    assert!(shown.iter().all(|(_, text)| text.is_empty()), "{shown:?}");
}
