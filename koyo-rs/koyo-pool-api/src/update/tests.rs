use super::*;
use crate::wire::Greeting;

fn release(text: &str) -> Release {
    text.parse().unwrap()
}

/// The first frame of a request to update, as every Koyo that ever sends one writes it.
const OPENING: &str = concat!(
    "6f000000",
    "a3",
    "6477697265",
    "01",
    "6772656c65617365",
    "65312e392e30",
    "66757064617465",
    "a2",
    "636b6579",
    "5820",
    "0101010101010101010101010101010101010101010101010101010101010101",
    "696368616c6c656e6765",
    "5820",
    "0202020202020202020202020202020202020202020202020202020202020202",
);

#[test]
fn the_first_frame_of_a_request_to_update_keeps_its_bytes() {
    let opening = Opening {
        wire: 1,
        release: release("1.9.0"),
        update: Asking {
            key: DeviceId::from_bytes([1; 32]),
            challenge: Challenge::from_bytes([2; 32]),
        },
    };
    let frame = framing::encode(&opening).unwrap();
    assert_eq!(hex::encode(&frame), OPENING);
    let greeting: Greeting = framing::decode(&frame[4..]).unwrap();
    assert_eq!(
        greeting,
        Greeting {
            wire: 1,
            release: release("1.9.0")
        },
        "a host that knows no update still reads its number and release"
    );
}

#[test]
fn what_each_side_signs_holds_no_wire_number_and_keeps_its_form() {
    let transcript = Transcript {
        caller: DeviceId::from_bytes([1; 32]),
        caller_address: "100.64.0.1:50000".parse().unwrap(),
        host: DeviceId::from_bytes([2; 32]),
        host_address: "[fd7a:115c:a1e0::2]:6278".parse().unwrap(),
    };
    let signed = transcript.message(Label::Update, Side::Host, &Challenge::from_bytes([9; 32]));
    let mut caller_ip = [0u8; 16];
    caller_ip[10..].copy_from_slice(&[0xff, 0xff, 100, 64, 0, 1]);
    let host_ip = "fd7a:115c:a1e0::2"
        .parse::<std::net::Ipv6Addr>()
        .unwrap()
        .octets();
    let expected = [
        b"koyo gateway update\0".as_slice(),
        &[2],
        &[9; 32],
        &[1; 32],
        &caller_ip,
        &50000u16.to_be_bytes(),
        &[2; 32],
        &host_ip,
        &6278u16.to_be_bytes(),
    ]
    .concat();
    assert_eq!(signed, expected);
    assert_ne!(
        signed,
        transcript.message(Label::Update, Side::Caller, &Challenge::from_bytes([9; 32]))
    );
    assert_ne!(
        signed,
        transcript.message(Label::Hello, Side::Host, &Challenge::from_bytes([9; 32])),
        "a hello's proof is no update's"
    );
}
