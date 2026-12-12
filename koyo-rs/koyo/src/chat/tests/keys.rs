//! Where the keyboard is in a chat's tab (`shell/keys.rs`): in its prompt only once the person
//! puts it there, and out of it again when they press anything but the prompt's box.

use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use koyo_agent::protocol::model::ItemBody;

use super::super::view::ChatView;
use super::drawing::{settled, shell_with_chat, shown_chat};
use crate::test_support::{PROMPT, click, keyboard_in, press_prompt};

fn typed(view: &Entity<ChatView>, cx: &TestAppContext) -> String {
    view.read_with(cx, |view, cx| {
        let composer = view.composer.read(cx);
        composer.text.read(cx).value().to_string()
    })
}

/// A chat brought back with the window, with what was said in it, the only tab there is.
#[gpui_kit::test]
fn a_chat_brought_back_has_the_keyboard_in_its_prompt_only_once_it_is_pressed(
    cx: &mut TestAppContext,
) {
    let (window, view, _) = shown_chat("chat-keys-back", cx);
    assert!(
        !keyboard_in(window, PROMPT, cx),
        "shown, it doesn't take the keyboard"
    );
    cx.simulate_input(window, "nowhere");
    assert_eq!(typed(&view, cx), "");

    press_prompt(window, cx);
    assert!(keyboard_in(window, PROMPT, cx), "pressed in its text");
    cx.simulate_input(window, "hello");
    assert_eq!(typed(&view, cx), "hello");
    press_prompt(window, cx);
    assert!(keyboard_in(window, PROMPT, cx), "pressed in its text again");
    cx.simulate_input(window, " there");
    assert_eq!(typed(&view, cx), "hello there");

    let press = |selector: &'static str, inset: f32, cx: &mut TestAppContext| {
        let mut vcx = VisualTestContext::from_window(window, cx);
        let bounds = vcx.debug_bounds(selector).expect(selector);
        let at = if inset > 0. {
            bounds.origin + point(px(inset), px(inset))
        } else {
            bounds.center()
        };
        vcx.simulate_click(at, Modifiers::default());
    };
    press("chat-row-0", 0., cx);
    assert!(!keyboard_in(window, PROMPT, cx), "pressed what was said");
    cx.simulate_input(window, " lost");
    assert_eq!(typed(&view, cx), "hello there");

    press("chat-composer", 5., cx);
    assert!(keyboard_in(window, PROMPT, cx), "pressed the box's edge");
}

/// A press on a button in what was said leaves the keyboard in the prompt, as one on any button
/// does (`shell/keys.rs`): on **Show more** under a long message, which opens it, and on the
/// button that copies it. Each is pressed from the prompt, so one that took the keyboard out
/// doesn't hide the other.
#[gpui_kit::test]
fn a_press_on_a_button_in_what_was_said_leaves_the_keyboard_in_the_prompt(
    cx: &mut TestAppContext,
) {
    let long = "- A point the prompt makes.\n".repeat(12);
    let mut said = settled("0001");
    let ItemBody::UserMessage(message) = &mut said.items[0].body else {
        panic!("the run's prompt comes first");
    };
    message.text.clone_from(&long);
    let (window, _, _, _) = shell_with_chat("chat-keys-buttons", said, cx);
    let height = |cx: &mut TestAppContext| {
        let row = VisualTestContext::from_window(window, cx).debug_bounds("chat-row-0");
        row.expect("the message's row").size.height
    };

    press_prompt(window, cx);
    assert!(keyboard_in(window, PROMPT, cx), "typing in the prompt");
    let closed = height(cx);
    click(window, "chat-show-more-0", cx);
    assert!(height(cx) > closed, "Show more opened the message");
    let after_more = keyboard_in(window, PROMPT, cx);

    press_prompt(window, cx);
    assert!(keyboard_in(window, PROMPT, cx), "typing in the prompt again");
    click(window, "copy-u", cx);
    let copied = cx.read_from_clipboard().and_then(|copied| copied.text());
    assert_eq!(copied, Some(long), "the button copied the message");
    let after_copy = keyboard_in(window, PROMPT, cx);

    assert_eq!(
        (after_more, after_copy),
        (true, true),
        "still typing in the prompt after Show more, and after the copy button"
    );
}
