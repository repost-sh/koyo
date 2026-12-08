//! The composer while its chat's worktree moves to another host (`docs/hosts.md` 6.3): closed,
//! saying where the worktree goes, while the move holds the chat.

use gpui_kit::{TestAppContext, VisualTestContext};

use super::chat;
use crate::chat::thread::ThreadEvent;
use crate::test_support::draw;

#[gpui_kit::test]
fn a_chat_a_move_holds_is_closed_and_says_where_its_worktree_goes(cx: &mut TestAppContext) {
    let chat = chat("chat-moving", cx);
    let held = |held: bool, cx: &mut TestAppContext| {
        let told = vec![ThreadEvent::Held(held)];
        chat.thread.update(cx, |thread, cx| thread.take_in(told, cx));
        draw(chat.window, cx);
    };
    let closed = |cx: &mut TestAppContext| {
        let drawn = VisualTestContext::from_window(chat.window, cx).debug_bounds("chat-composer-closed");
        let said = chat.composer.read_with(cx, |composer, _| {
            (composer.closed().map(|said| said.to_string()), composer.can_send("hi"))
        });
        (drawn.is_some(), said)
    };
    chat.composer.update(cx, |composer, cx| composer.set_moving(Some("buildbox".into()), cx));
    held(false, cx);
    assert_eq!(closed(cx), (false, (None, true)), "its worktree under way, it isn't held yet");
    held(true, cx);
    assert_eq!(
        closed(cx),
        (true, (Some("Moving to buildbox…".to_owned()), false)),
        "held, it's closed and sends nothing"
    );
    held(false, cx);
    assert_eq!(closed(cx), (false, (None, true)), "let go, it's open again");
}
