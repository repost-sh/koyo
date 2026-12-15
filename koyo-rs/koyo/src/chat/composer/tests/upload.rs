//! A message's files go up to the host as it's sent (`docs/remote.md` 6.4): the message names
//! them as the host does, the next waits meanwhile, and the draft's copies go once it has gone.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gpui_kit::{AppContext as _, TestAppContext};
use koyo_agent::ids::RunId;
use koyo_agent::methods::{DeliveredAs, Sent};
use serde_json::{Value, json};

use super::attach::{attaching, kept_files, picture, send, tiles};
use super::type_in;
use crate::chat::tests::asks::Asking;
use crate::chat::tests::stand_in::{Call, Reply, StandIn, until};

/// The host's answer to a file sent up: the file it named it as.
fn written(call: &Call) -> Reply {
    let written = &call.params;
    Reply::of(json!({ "file": "0042.png", "name": written["name"], "mime": written["mime"] }))
}

fn sent() -> Reply {
    let sent = Sent {
        run_id: RunId("r1".into()),
        delivered: DeliveredAs::Started,
    };
    Reply::of(serde_json::to_value(sent).unwrap())
}

/// The chat `name`, with a picture attached and "Look" typed, talking to `host`.
fn with_a_picture(
    name: &str,
    host: &StandIn,
    cx: &mut TestAppContext,
) -> (Asking, PathBuf) {
    let (chat, folder) = attaching(name, cx);
    let chats = chat.composer.read_with(cx, |composer, _| composer.chats.clone());
    chats.update(cx, |chats, cx| chats.use_over(host.connecting(), cx));
    chat.composer.update(cx, |composer, cx| {
        composer.attach(vec![crate::chat::attachments::Source::Picture(picture())], cx);
    });
    until(cx, "the picture is kept", |cx| {
        chat.composer.read_with(cx, |composer, _| !composer.attaching())
    });
    type_in(&chat, "Look", cx);
    (chat, folder)
}

#[gpui_kit::test]
fn a_message_names_its_files_as_the_host_has_them_and_the_drafts_copies_go(
    cx: &mut TestAppContext,
) {
    let host = StandIn::start("chat-upload-host", |call| match call.method {
        "WriteAttachment" => written(call),
        "SendTurn" => sent(),
        _ => Reply::of(json!({})),
    });
    let (chat, folder) = with_a_picture("chat-upload", &host, cx);

    let composer = chat.composer.clone();
    let waits = cx.update_window(chat.window, |_, window, cx| {
        composer.update(cx, |composer, cx| {
            composer.send(window, cx);
            (composer.text).update(cx, |text, cx| text.set_value("and this", window, cx));
            !composer.can_send(&composer.text.read(cx).value())
        })
    });
    assert!(waits.unwrap(), "the next message waits for the files to go up");

    until(cx, "the message goes", |_| !host.of("SendTurn").is_empty());
    let uploaded = &host.of("WriteAttachment")[0];
    assert_eq!(
        STANDARD.decode(uploaded["data"].as_str().unwrap()).unwrap(),
        picture()
    );
    assert_eq!(
        (&uploaded["name"], &uploaded["mime"]),
        (&json!("Pasted image"), &json!("image/png"))
    );
    let prompt = &host.of("SendTurn")[0]["prompt"];
    assert_eq!(prompt["text"], "Look");
    assert_eq!(
        prompt["attachments"],
        json!([{ "file": "0042.png", "name": "Pasted image", "mime": "image/png" }]),
    );
    until(cx, "the draft's copy goes", |_| kept_files(&folder) == 0);
    assert_eq!(tiles(&chat, cx), 0);
}

#[gpui_kit::test]
fn a_message_sent_again_sends_its_files_again_under_the_same_id(cx: &mut TestAppContext) {
    let sends = AtomicUsize::new(0);
    let host = StandIn::start("chat-upload-again-host", move |call| match call.method {
        "WriteAttachment" => written(call),
        "SendTurn" if sends.fetch_add(1, Ordering::SeqCst) == 0 => {
            Reply::refused("The chat is busy.")
        }
        "SendTurn" => sent(),
        _ => Reply::of(json!({})),
    });
    let (chat, folder) = with_a_picture("chat-upload-again", &host, cx);

    send(&chat, cx);
    until(cx, "the message comes back", |cx| tiles(&chat, cx) == 1);
    assert_eq!(chat.typed(cx), "Look");
    assert_eq!(kept_files(&folder), 1, "its file stays with the draft");

    send(&chat, cx);
    until(cx, "the draft's copy goes", |_| kept_files(&folder) == 0);
    assert_eq!(
        host.of("WriteAttachment").len(),
        2,
        "a host started since has let go of it"
    );
    let ids: Vec<Value> = (host.of("SendTurn").iter())
        .map(|params| params["prompt"]["messageId"].clone())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
}
