//! Which terminal is a chat's: the one of its worktree that runs the chat.

use koyo_term_control::CliChat;

use super::*;

/// The person's open of a chat makes its terminal, and every open of it after finds that one,
/// whatever other terminals the worktree has, a held client's among them; a held client asking
/// for the chat is refused, and learns nothing of the chat's terminal.
#[test]
fn a_chats_terminal_is_the_one_that_runs_it() {
    let server = server("termd-held-chats-found");
    let chat = CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    };
    let held = held(&server, ClientKind::Relay);
    let mine = held.open(&waiting(of(Selector::Current))).unwrap();

    let person = person(&server);
    let opens_the_chat = || {
        let at = of(Selector::Path(server.web.clone()));
        person.open(&OpenRequest::new(at, Program::Chat(chat.clone()))).unwrap()
    };
    let chats = opens_the_chat();
    assert_ne!(chats.handle, mine.handle);
    assert_eq!(chats.chat.as_ref(), Some(&chat));
    assert_eq!(opens_the_chat().handle, chats.handle);

    let asks = OpenRequest::new(of(Selector::Current), Program::Chat(chat));
    let refused = match held.connection.open(&asks) {
        Err(ClientError::Protocol(error)) => error,
        other => panic!("{other:?}"),
    };
    let told = format!("{refused:?}");
    assert!(!told.contains(&chats.handle.0), "the chat's terminal's handle given: {told}");
    assert_eq!((refused.code, refused.details), (ErrorCode::ScopeDenied, None), "{told}");
}
