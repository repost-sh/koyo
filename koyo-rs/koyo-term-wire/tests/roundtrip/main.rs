//! Every message kind survives encoding, framing in arbitrary pieces, and decoding.

use bytes::Bytes;
use koyo_term_wire::message::{decode_cbor, encode_cbor};
use koyo_term_wire::{
    ClientKind, Decoder, FrameKind, Hello, HelloHead, Input, Message, Output, PROTOCOL, Speaks,
};

use samples::every_message;

mod reads;
mod samples;

#[test]
fn every_message_round_trips_through_a_stream_fed_in_pieces() {
    let messages = every_message();
    let mut stream = Vec::new();
    for message in &messages {
        message.encode(&mut stream).unwrap();
    }
    for piece in [1, 7, 4096, stream.len()] {
        let mut decoder = Decoder::new();
        let mut got = Vec::new();
        for chunk in stream.chunks(piece) {
            decoder.feed(chunk);
            while let Some(frame) = decoder.next_frame().unwrap() {
                got.push(Message::decode(frame).unwrap());
            }
        }
        assert_eq!(got.len(), messages.len(), "piece size {piece}");
        for (back, want) in got.iter().zip(&messages) {
            assert_eq!(back, want);
        }
        assert_eq!(decoder.pending(), 0);
    }
}

#[test]
fn hot_frames_cost_their_header_and_nothing_more() {
    let mut out = Vec::new();
    Message::Output(Output {
        index: 0,
        offset: 0,
        bytes: Bytes::from(vec![0u8; 65_536]),
    })
    .encode(&mut out)
    .unwrap();
    assert_eq!(out.len(), 4 + Output::HEADER + 65_536);
    let mut out = Vec::new();
    Message::Input(Input {
        index: 0,
        bytes: Bytes::from_static(b"a"),
    })
    .encode(&mut out)
    .unwrap();
    assert_eq!(out.len(), 4 + Input::HEADER + 1);
}

#[test]
fn a_control_frame_with_bad_cbor_is_an_error_not_a_panic() {
    let mut decoder = Decoder::new();
    decoder.feed(&[0x03, 3, 0, 0, 0xff, 0xff, 0xff]);
    let frame = decoder.next_frame().unwrap().unwrap();
    assert!(Message::decode(frame).is_err());
}

#[test]
fn a_paste_that_isnt_utf8_is_an_error_not_a_panic() {
    let mut decoder = Decoder::new();
    decoder.feed(&[0x14, 5, 0, 0, 1, 0, 0, 0, 0xff]);
    let frame = decoder.next_frame().unwrap().unwrap();
    assert!(Message::decode(frame).is_err());
}

/// A hello of a later protocol, whatever else it carries: its protocol and its client's
/// version, the release, in the form every protocol keeps.
#[derive(serde::Serialize)]
struct LaterHello {
    protocol: u32,
    client: LaterClient,
    shape: u64,
}

#[derive(serde::Serialize)]
struct LaterClient {
    version: String,
    traits: Vec<String>,
}

#[test]
fn what_a_hello_speaks_reads_the_same_whatever_else_it_carries() {
    let later = LaterHello {
        protocol: PROTOCOL + 1,
        client: LaterClient {
            version: "2.0.0".into(),
            traits: vec!["a later shape".into()],
        },
        shape: 9,
    };
    let mut out = Vec::new();
    encode_cbor(FrameKind::Hello, &later, &mut out).unwrap();
    let mut decoder = Decoder::new();
    decoder.feed(&out);
    let frame = decoder.next_frame().unwrap().unwrap();
    assert!(
        Message::decode(frame.clone()).is_err(),
        "not this protocol's hello"
    );
    let head: HelloHead = decode_cbor(frame.kind, &frame.payload).unwrap();
    assert_eq!(
        head.speaks(),
        Speaks {
            protocol: PROTOCOL + 1,
            release: "2.0.0".into(),
        }
    );
    let ours = Hello::new(ClientKind::App, "koyo", "1.8.0");
    let mut out = Vec::new();
    Message::Hello(ours.clone()).encode(&mut out).unwrap();
    let mut decoder = Decoder::new();
    decoder.feed(&out);
    let frame = decoder.next_frame().unwrap().unwrap();
    let head: HelloHead = decode_cbor(frame.kind, &frame.payload).unwrap();
    assert_eq!(head.speaks(), ours.speaks());
}
