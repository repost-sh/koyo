//! A message's files going up to the host in pieces and coming back: against the compiled
//! host, a file over two pieces long, which comes back the same; against a stand-in host, the
//! pieces as the client sends them.

#![expect(
    clippy::unwrap_used,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "support/clients.rs"]
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
mod clients;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
mod support;

use std::io::Cursor;

use clients::{connecting, real};
use koyo_agent::ATTACHMENT_PIECE_BYTES;
use koyo_agent::kept::Rendition;
use koyo_chat_api::stand_in::Reply;
use serde_json::json;
use support::{scratch, stand_in};

const PIECE: usize = ATTACHMENT_PIECE_BYTES;

/// `size` bytes, each from where it is, so a piece out of place shows.
fn bytes_of(size: usize) -> Vec<u8> {
    (0..size)
        .map(|at| u8::try_from(at * 31 % 251).unwrap())
        .collect()
}

#[test]
fn a_file_of_nine_mib_goes_up_to_the_host_and_comes_back_the_same() {
    let dir = scratch();
    let own = real(&dir);
    let client = own.session();
    let file = bytes_of(9 * 1024 * 1024);

    let attachment = (client.upload("failure.png", "image/png", &mut Cursor::new(&file))).unwrap();

    assert_eq!(
        (attachment.name.as_str(), attachment.mime.as_str()),
        ("failure.png", "image/png")
    );
    let extension = std::path::Path::new(&attachment.file).extension();
    assert_eq!(extension.and_then(|it| it.to_str()), Some("png"));
    let kept = dir.root().join("attachments").join(&attachment.file);
    assert!(
        std::fs::read(kept).unwrap() == file,
        "the host kept another file"
    );
    let mut back = Vec::new();
    client
        .download(&attachment.file, Rendition::Whole, &mut back)
        .unwrap();
    assert!(back == file, "the file came back changed");
    own.stop_for_good().unwrap();
}

/// The sizes of the pieces a file of `size` bytes goes up in, as a stand-in host receives
/// them: one upload's, the last alone saying what the file is.
fn pieces_of(size: usize) -> Vec<usize> {
    let dir = scratch();
    let file = bytes_of(size);
    let host = stand_in(&dir, |call| {
        let written = &call.params;
        Reply::of(json!({ "file": "kept.png", "name": written["name"], "mime": written["mime"] }))
    });
    let session = connecting(&dir);

    let attachment = (session.upload("failure.png", "image/png", &mut Cursor::new(&file))).unwrap();

    assert_eq!(attachment.file, "kept.png");
    assert_eq!(host.methods(), ["WriteAttachment"]);
    serde_json::from_value(host.of("WriteAttachment")[0]["pieces"].clone()).unwrap()
}

#[test]
fn a_file_goes_up_in_whole_pieces_then_what_is_left() {
    assert_eq!(pieces_of(2 * PIECE + 3), [PIECE, PIECE, 3]);
}

#[test]
fn a_file_that_fills_its_pieces_ends_with_an_empty_one() {
    assert_eq!(pieces_of(PIECE), [PIECE, 0]);
    assert_eq!(pieces_of(0), [0]);
}
