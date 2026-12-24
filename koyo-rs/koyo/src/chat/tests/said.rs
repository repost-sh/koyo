//! What a person said, in the timeline: markdown drawn as an answer's is, a long message cut to a
//! few lines until it's opened.

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use koyo_agent::ids::ItemId;
use koyo_agent::model::ItemBody;

use super::super::thread::ChatThread;
use super::super::view::ChatView;
use super::drawing::{settled_with, shell_with_chat};
use crate::test_support::draw;

/// What the view of item `id`'s text renders, once it has drawn one.
fn rendered(thread: &Entity<ChatThread>, id: &str, cx: &TestAppContext) -> Option<String> {
    thread.read_with(cx, |thread, cx| {
        let text = thread.drawn_text(&ItemId(id.into()))?;
        Some(text.read(cx).rendered_text().as_str().to_owned())
    })
}

/// A chat whose person said `text`.
fn saying(
    name: &str,
    text: &str,
    cx: &mut TestAppContext,
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<ChatView>,
    Entity<ChatThread>,
) {
    let mut shown = settled_with("0001", Vec::new());
    if let ItemBody::UserMessage(message) = &mut shown.items[0].body {
        message.text = text.into();
    }
    let (window, _, view, thread) = shell_with_chat(name, shown, cx);
    draw(window, cx);
    (window, view, thread)
}

#[gpui_kit::test]
fn a_persons_message_is_markdown_drawn_as_an_answer_is(cx: &mut TestAppContext) {
    let said = "## Plan\n\n**Read** `main.rs`, then *check* it:\n\n- one\n- [docs](https://koyo.codes)\n\n> quoted";
    let (_, _, thread) = saying("chat-said-markdown", said, cx);
    let shown = rendered(&thread, "u", cx).expect("its words have a text view");
    for words in [
        "Plan",
        "Read main.rs, then check it:",
        "one",
        "docs",
        "quoted",
    ] {
        assert!(shown.contains(words), "{words:?} in {shown:?}");
    }
    for mark in ["## ", "**", "`", "- ", "](", "> "] {
        assert!(
            !shown.contains(mark),
            "{mark:?} is markdown, not words: {shown:?}"
        );
    }
    assert!(
        rendered(&thread, "a", cx).is_some(),
        "an answer's are drawn the same way"
    );
}

#[gpui_kit::test]
fn a_long_message_is_cut_to_eight_lines_until_it_is_opened(cx: &mut TestAppContext) {
    let said = (1..=20).fold(String::new(), |said, line| {
        said + &format!("- line {line}\n")
    });
    let (window, view, thread) = saying("chat-said-long", &said, cx);
    let height = |cx: &mut TestAppContext| {
        let row = VisualTestContext::from_window(window, cx).debug_bounds("chat-row-0");
        row.unwrap().size.height
    };
    let clamped = |cx: &TestAppContext| {
        thread.read_with(cx, |thread, cx| {
            let text = thread.drawn_text(&ItemId("u".into())).unwrap();
            text.read(cx).is_clamped()
        })
    };
    let closed = height(cx);
    assert!(clamped(cx), "cut short");

    let timeline = view.read_with(cx, |view, _| view.showing().unwrap().timeline.clone());
    let id = timeline.read_with(cx, |timeline, _| timeline.rows[0].id.clone());
    timeline.update(cx, |timeline, cx| timeline.toggle(id.clone(), 0, cx));
    draw(window, cx);
    assert!(
        height(cx) > closed * 1.5,
        "all of it: {closed:?} to {:?}",
        height(cx)
    );

    timeline.update(cx, |timeline, cx| timeline.toggle(id, 0, cx));
    draw(window, cx);
    assert!(clamped(cx));
    assert_eq!(height(cx), closed);
}
