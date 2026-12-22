//! A member joining again while connected, as running `koyo remote join` again with a new code
//! does: it is told it was a member already, the code is spent, and its connections stay as they
//! were, so neither side ever shows the other dropped.

use koyo_gateway_control::{DeviceId, Signer as _};
use koyo_pool_api::failure::ErrorCode;
use koyo_pool_api::joining::JoinError;

use super::by_hand::{Device, Heard};
use super::{Feed, Host, member_in};

/// Checks every snapshot of each of `feeds` from the latest read until one lists a device that
/// joins `host` now: each shows its feed's peer connected.
fn never_dropped(host: &Host, feeds: &mut [(&mut Feed, DeviceId)]) -> DeviceId {
    let marker = Device::new();
    marker.join(host);
    for (feed, peer) in feeds {
        loop {
            let connected = member_in(&feed.last, *peer).is_some_and(|member| member.connected);
            assert!(connected, "the peer shows dropped: {:?}", feed.last);
            if member_in(&feed.last, marker.device()).is_some() {
                break;
            }
            feed.next("the marker's join");
        }
    }
    marker.device()
}

#[test]
fn a_device_joining_again_keeps_its_exchange() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    let exchange = phone.exchange(&alpha);
    exchange.opening(false);
    let mut feed = Feed::of(&alpha);
    feed.until("the device connected", |snapshot| {
        member_in(snapshot, phone.device()).is_some_and(|member| member.connected)
    });

    let code = alpha.code();
    let again = phone.join_at(code.address, code.secret).unwrap();
    assert!(!again.joined, "the member joining again was told it joined");
    let marker = never_dropped(&alpha, &mut [(&mut feed, phone.device())]);
    loop {
        match exchange.next() {
            Heard::Pool(pool) if pool.is_member(&marker) => break,
            Heard::Ended(ended) => panic!("the device's exchange ended: {ended:?}"),
            Heard::Pool(_) | Heard::Records { .. } | Heard::AppStarted => {}
        }
    }
}

#[test]
fn a_gateway_joining_again_stays_connected_and_spends_the_code() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let mut alphas = Feed::of(&alpha);
    let mut betas = Feed::of(&beta);
    let code = alpha.code();
    let joined = beta
        .client()
        .join(code.address, code.secret, false)
        .unwrap();
    assert_eq!(joined.members, 2);
    assert!(!joined.joined, "a member joining again was told it joined");
    never_dropped(
        &alpha,
        &mut [(&mut alphas, beta.device()), (&mut betas, alpha.device())],
    );
    let after = Device::new().join_at(code.address, code.secret);
    assert!(
        matches!(&after, Err(JoinError::Refused(failure)) if failure.code == ErrorCode::CodeRefused),
        "the code the member joined again with worked again: {after:?}"
    );
}
