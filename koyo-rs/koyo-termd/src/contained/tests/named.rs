//! Which terminal is a chat's: the one that runs the chat, whatever another is called.

use koyo_term_control::CliChat;

use super::*;

/// A held client that names a terminal of its worktree after a chat it learnt of in its
/// container, as the app names the chat's terminal, never has the person's chat shown its
/// program: the app's open of the chat's terminal by that name finds no terminal of the chat,
/// and the name is taken; once the person closes the client's terminal, the chat's opens under
/// it, and the client, asking for a chat by that name, learns nothing of the chat's terminal.
#[test]
fn a_terminal_a_held_client_names_after_a_chat_is_never_that_chats() {
    let server = server("termd-held-named");
    let chat = CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    };
    let name: String = chat.id.chars().filter(|c| *c != '-').collect();
    let held = held(&server, ClientKind::Relay);
    let squat = held.open(waiting(&name, of(Selector::Current))).unwrap();

    let person = person(&server);
    let opens_the_chat = || {
        let request = OpenRequest::new(
            of(Selector::Path(server.web.clone())),
            Naming::Exactly(name.clone()),
            Program::Chat(chat.clone()),
        );
        person.open(OpenRequest {
            respawn: true,
            ..request
        })
    };
    let shown = opens_the_chat();
    assert_eq!(shown.as_ref().map(|record| &record.handle).ok(), None, "{shown:?}");
    assert_eq!(shown.unwrap_err(), ErrorCode::NameTaken);

    let close = RequestBody::Close {
        handle: squat.handle.clone(),
        force: true,
    };
    person.ask(close).unwrap();
    person.heard_until(&squat.handle, |kind| matches!(kind, EventKind::Closed));
    let chats = opens_the_chat().unwrap();
    assert_ne!(chats.handle, squat.handle);
    let another = CliChat {
        provider: chat.provider.clone(),
        id: "1c6f7a1b-7b4d-4d69-8e1f-1e4b4a1a8b22".into(),
    };
    assert_eq!((chats.name, chats.chat), (name.clone(), Some(chat)));

    let asks = OpenRequest::new(of(Selector::Current), Naming::Exactly(name), Program::Chat(another));
    assert_eq!(held.open(asks).unwrap_err(), ErrorCode::ScopeDenied, "the chat's terminal is named");
}

/// A held client that renames its terminal to the name a chat's terminal of its worktree has is
/// refused as an open by that name is, with nothing of the chat's terminal: not its handle.
#[test]
fn a_held_clients_rename_to_a_chats_terminals_name_learns_nothing_of_it() {
    let server = server("termd-held-rename");
    let chat = CliChat {
        provider: "claude".into(),
        id: "2d7a8b2c-8c5e-4e7a-9f20-2f5c5b2b9c33".into(),
    };
    let name: String = chat.id.chars().filter(|c| *c != '-').collect();
    let person = person(&server);
    let request = OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly(name.clone()), Program::Chat(chat));
    let chats = person.open(request).unwrap();
    let held = held(&server, ClientKind::Relay);
    let mine = held.open(waiting("mine", of(Selector::Current))).unwrap();
    let rename = RequestBody::Rename { handle: mine.handle, name: Some(name), title: None, labels: None };
    let refused = match held.connection.request(rename) {
        Err(ClientError::Protocol(error)) => error,
        other => panic!("{other:?}"),
    };
    let told = format!("{refused:?}");
    assert!(!told.contains(&chats.handle.0), "the chat's terminal's handle given: {told}");
    assert_eq!((refused.code, refused.details), (ErrorCode::ScopeDenied, None), "{told}");
}
