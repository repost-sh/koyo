//! The composer while its chat's worktree moves to another host (`docs/hosts.md` 6.3): closed,
//! saying where the worktree goes beside a spinner, while the move holds the chats of its folder.

use gpui_kit::{TestAppContext, VisualTestContext};
use koyo_agent::agent_client::Notice;
use koyo_agent::protocol::events::Event;
use koyo_agent::protocol::moves::FolderHeld;

use super::chat;
use crate::checklist::{Line, Mark};
use crate::test_support::draw;

#[gpui_kit::test]
fn a_chat_a_move_holds_is_closed_and_says_where_its_worktree_goes(cx: &mut TestAppContext) {
    let chat = chat("chat-moving", cx);
    let (chats, cwd) = (chat.composer)
        .read_with(cx, |composer, _| (composer.chats.clone(), composer.cwd.clone()));
    let held = |held: bool, cx: &mut TestAppContext| {
        let cwd = cwd.display().to_string();
        let told = Notice::Event(Box::new(Event::FolderHeld(FolderHeld { cwd, held })));
        chats.update(cx, |chats, cx| chats.take_in(vec![told], cx));
        draw(chat.window, cx);
    };
    let closed = |cx: &mut TestAppContext| {
        let drawn = VisualTestContext::from_window(chat.window, cx).debug_bounds("chat-composer-closed");
        let said = chat.composer.read_with(cx, |composer, _| {
            (composer.closed(), composer.can_send("hi"))
        });
        (drawn.is_some(), said)
    };
    chat.composer.update(cx, |composer, cx| composer.set_moving(Some("buildbox".into()), cx));
    held(false, cx);
    assert_eq!(closed(cx), (false, (None, true)), "its worktree under way, it isn't held yet");
    held(true, cx);
    assert_eq!(
        closed(cx),
        (true, (Some(Line::marked(Mark::Working, "Moving to buildbox")), false)),
        "held, it's closed, says where it goes beside a spinner and sends nothing"
    );
    held(false, cx);
    assert_eq!(closed(cx), (false, (None, true)), "let go, it's open again");
}
