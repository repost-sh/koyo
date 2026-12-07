//! What a member's word can't do to a host's pool (`docs/remote.md` 4): put an address off the
//! network in it, which the gateway would call, or fill it past the most keys a frame carries.

use std::net::{SocketAddr, TcpStream};

use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{
    ControlMessage, DeviceId, DialError, Intent, MAX_KEYS, Pool, Refusal, Signer as _,
};

use super::by_hand::Device;
use super::{Host, joined_by_code, wait_until};

/// An address the loopback network the tests' gateways run on doesn't admit.
fn elsewhere() -> SocketAddr {
    "192.0.2.1:6278".parse().unwrap()
}

/// The pool `host` keeps in its file.
fn saved(host: &Host) -> Pool {
    serde_json::from_str(&std::fs::read_to_string(host.dir.pool()).unwrap()).unwrap()
}

/// How `control` ended: what the read that found its end said.
fn ending(control: &TcpStream) -> FrameError {
    loop {
        if let Err(error) = framing::read::<ControlMessage>(control) {
            return error;
        }
    }
}

#[test]
fn an_entry_whose_address_is_off_the_network_is_refused() {
    let alpha = Host::start("alpha");
    let code = alpha.code();
    let outsider = Device::listening_at(elsewhere());
    let (_stream, refused) = outsider.call(alpha.address(), Intent::Control, Some(code.secret));
    assert!(
        matches!(refused, Err(DialError::Refused(Refusal::BadEntry))),
        "a device listening off the network joined: {refused:?}"
    );
    assert_eq!(alpha.members().len(), 1);

    let phone = Device::new();
    let (control, joined) = phone.call(alpha.address(), Intent::Control, Some(code.secret));
    assert!(
        joined.is_ok_and(|dialed| joined_by_code(&dialed)),
        "the refused entry spent the code"
    );
    let moved = Pool::of_one(phone.device(), phone.says(Some(elsewhere()), 2));
    framing::write(&control, &ControlMessage::Merge(moved)).unwrap();
    let after = Pool::of_one(phone.device(), phone.says(None, 3));
    framing::write(&control, &ControlMessage::Merge(after)).unwrap();
    wait_until("alpha takes the phone's later word", || {
        saved(&alpha)
            .member(&phone.device())
            .is_some_and(|entry| entry.at() == 3)
    });
    assert!(
        alpha
            .members()
            .iter()
            .all(|member| member.address != Some(elsewhere())),
        "alpha took an address off the network"
    );
}

/// A pool of `count` made-up devices, every one removed.
fn removals(count: usize) -> Pool {
    let mut pool = Pool::default();
    for n in 0..count {
        let mut key = [0xee; 32];
        key[..8].copy_from_slice(&n.to_le_bytes());
        assert!(!pool.remove(DeviceId::from_bytes(key)).unwrap().is_empty());
    }
    pool
}

#[test]
fn a_merge_past_the_most_keys_is_refused_whole_and_its_connection_closed() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    let control = phone.join(&alpha);
    assert_eq!(saved(&alpha).keys(), 2);
    framing::write(&control, &ControlMessage::Merge(removals(MAX_KEYS - 1))).unwrap();
    let ended = ending(&control);
    assert!(
        !ended.is_timeout(),
        "alpha kept a connection whose merge it couldn't take"
    );
    assert_eq!(
        saved(&alpha).keys(),
        2,
        "alpha took some of a merge too big to take"
    );

    let (control, again) = phone.call(alpha.address(), Intent::Control, None);
    assert!(again.is_ok_and(|dialed| !joined_by_code(&dialed)));
    framing::write(&control, &ControlMessage::Merge(removals(MAX_KEYS - 2))).unwrap();
    wait_until("alpha takes a merge that fills it", || {
        saved(&alpha).keys() == MAX_KEYS
    });
    assert!(alpha.member(phone.device()).is_some());
}
