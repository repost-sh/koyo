//! A member joining again while connected (`docs/remote.md` 4; 8.2, where running the command
//! again with a new code is the repair): it is told it was a member already, and the link the two
//! have stays as it was, whichever key is lower and whichever of the two called it. The gateways
//! beat [`STILL`](super::STILL), so neither calls the other on its own: their link is the call the
//! test has one of them make, by starting it again, and a link dropped stays dropped for the feeds
//! to show.

use koyo_gateway_control::{ControlMessage, DeviceId, DialError, Refusal, Signer as _, framing};

use super::by_hand::Device;
use super::{Feed, Host, joined_by_code, member_in, never_dropped, wait_until};

/// A device that joins again over the link it called, as a phone that scans a code again does:
/// the host keeps that link, which carries what comes next, and its feed never shows the device
/// dropped. The device is the test's own and calls nothing unless told, so a host that replaced
/// the link with the join's connection, which the device lets go, would have dropped it for good.
#[test]
fn a_device_joining_again_over_the_link_it_called_keeps_that_link() {
    let alpha = Host::still("alpha");
    let phone = Device::new();
    let control = phone.join(&alpha);
    let mut feed = Feed::of(&alpha);
    feed.until("the device connected", |snapshot| {
        member_in(snapshot, phone.device()).is_some_and(|member| member.connected)
    });

    let code = alpha.code();
    let (again, joined) = phone.call(alpha.address(), phone.control(), Some(code.secret));
    assert!(
        joined.as_ref().is_ok_and(|dialed| !joined_by_code(dialed)),
        "the member joining again wasn't admitted as a member: {joined:?}"
    );
    drop(again);
    never_dropped(&alpha, &mut [(&mut feed, phone.device())]);
    for what in ["the pool", "the marker's join"] {
        match framing::read::<ControlMessage>(&control) {
            Ok(ControlMessage::Merge(_)) => {}
            other => panic!("the device's link carried no merge for {what}: {other:?}"),
        }
    }
}

#[test]
fn the_lower_key_joining_again_leaves_the_link_as_it_was() {
    joins_again(true);
}

#[test]
fn the_higher_key_joining_again_leaves_the_link_as_it_was() {
    joins_again(false);
}

/// Two joined gateways, of which the one with the lower key joins the other again if `lower`,
/// the one with the higher if not: once over a link it called, once over one the other called.
/// From each join until a device that joins after it is listed on both, every snapshot of each
/// one's feed shows the other connected, and the code it joined with is spent.
fn joins_again(lower: bool) {
    let alpha = Host::still("alpha");
    let beta = Host::still("beta");
    beta.join(&alpha);
    let (joining, other) = if (alpha.device() < beta.device()) == lower {
        (&alpha, &beta)
    } else {
        (&beta, &alpha)
    };
    let (joining_key, other_key) = (joining.device(), other.device());
    for (caller, callee, caller_key) in [
        (joining, other, joining_key),
        (other, joining, other_key),
    ] {
        let port = caller.address().port();
        caller.stop();
        wait_until("the one stopped dropped", || !connected(callee, caller_key));
        caller.launch(port);
        wait_until("the two connected over the call made on starting", || {
            connected(joining, other_key) && connected(other, joining_key)
        });
        let mut joining_feed = Feed::of(joining);
        let mut other_feed = Feed::of(other);
        let members = other.members().len();
        let code = other.code();
        let joined = joining.client().join(code.address, code.secret, false).unwrap();
        assert_eq!(joined.members, members);
        assert!(!joined.joined, "a member joining again was told it joined");
        never_dropped(
            other,
            &mut [
                (&mut joining_feed, other_key),
                (&mut other_feed, joining_key),
            ],
        );
        let device = Device::new();
        let (_call, after) = device.call(other.address(), device.control(), Some(code.secret));
        assert!(
            matches!(after, Err(DialError::Refused(Refusal::CodeRefused))),
            "the code the member joined again with worked again: {after:?}"
        );
    }
}

/// Whether `host` lists `peer` connected.
fn connected(host: &Host, peer: DeviceId) -> bool {
    host.member(peer).is_some_and(|member| member.connected)
}
