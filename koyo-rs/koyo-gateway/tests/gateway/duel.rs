//! Two gateways calling each other at once (`docs/remote.md` 5.3): of the two control
//! connections the one called by the lower key stays, and the peer never shows as dropped while
//! one of the two is going to stay. The other gateway of the duel is the test's own
//! (`by_hand`), so each step happens in the order the test sets, by construction: its call and
//! the real gateway's are both open at once, the loser closed by whichever side keeps the
//! winner first, as a gateway closes it.

use std::net::{Shutdown, TcpListener, TcpStream};

use koyo_gateway_control::{ControlMessage, DeviceId, Intent, Signer as _, framing};

use super::by_hand::{Device, Held};
use super::{Beating, Feed, Host, joined_by_code, member_in, never_dropped};

/// A device whose gateway listens on `listener`, its key above `key` or below it.
fn keyed(listener: &TcpListener, above: bool, key: DeviceId) -> Device {
    loop {
        let device = Device::listening_at(listener.local_addr().unwrap());
        if (device.device() > key) == above {
            return device;
        }
    }
}

/// Reads `control` until the gateway at its other end sends its pool, which it does once it
/// runs the connection.
fn pool_sent(control: &TcpStream) {
    while !matches!(
        framing::read::<ControlMessage>(control).unwrap(),
        ControlMessage::Merge(_)
    ) {}
}

#[test]
fn when_the_hosts_call_stays_the_peer_never_shows_dropped() {
    let alpha = Host::start("alpha");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let peer = keyed(&listener, true, alpha.device());
    let mut feed = Feed::of(&alpha);

    let code = alpha.code();
    let (losing, joined) = peer.call(alpha.address(), Intent::Control, Some(code.secret));
    assert!(joined.is_ok_and(|dialed| joined_by_code(&dialed)));
    let winning = Held::take(&listener);
    assert_eq!(
        winning.hello.key,
        alpha.device(),
        "alpha didn't call its new host"
    );
    losing.set_read_timeout(Some(super::WAIT)).unwrap();
    pool_sent(&losing);
    let beating = Beating::on(&losing);
    feed.until("the peer connected on its own call", |snapshot| {
        member_in(snapshot, peer.device()).is_some_and(|member| member.connected)
    });

    winning.prove(&peer).unwrap();
    assert!(beating.stop());
    losing.shutdown(Shutdown::Both).unwrap();
    winning.admit(&peer).unwrap();
    pool_sent(&winning.stream);
    let beating = Beating::on(&winning.stream);
    never_dropped(&alpha, &mut [(&mut feed, peer.device())]);
    assert!(beating.stop());
}

#[test]
fn when_the_peers_call_stays_the_peer_never_shows_dropped() {
    let alpha = Host::start("alpha");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let peer = keyed(&listener, false, alpha.device());
    let mut feed = Feed::of(&alpha);

    let code = alpha.code();
    let (joining, joined) = peer.call(alpha.address(), Intent::Control, Some(code.secret));
    assert!(joined.is_ok_and(|dialed| joined_by_code(&dialed)));
    let losing = Held::take(&listener);
    assert_eq!(
        losing.hello.key,
        alpha.device(),
        "alpha didn't call its new host"
    );
    feed.until("the peer connected on its joining call", |snapshot| {
        member_in(snapshot, peer.device()).is_some_and(|member| member.connected)
    });
    drop(joining);
    feed.until("the peer's joining connection gone", |snapshot| {
        member_in(snapshot, peer.device()).is_some_and(|member| !member.connected)
    });
    losing.prove(&peer).unwrap();
    losing.admit(&peer).unwrap();
    pool_sent(&losing.stream);
    let beating = Beating::on(&losing.stream);
    feed.until("the peer connected on alpha's call", |snapshot| {
        member_in(snapshot, peer.device()).is_some_and(|member| member.connected)
    });

    let (winning, called) = peer.call(alpha.address(), Intent::Control, None);
    assert!(called.is_ok_and(|dialed| !joined_by_code(&dialed)));
    let _ = losing.stream.shutdown(Shutdown::Both);
    beating.stop();
    winning.set_read_timeout(Some(super::WAIT)).unwrap();
    pool_sent(&winning);
    let beating = Beating::on(&winning);
    never_dropped(&alpha, &mut [(&mut feed, peer.device())]);
    assert!(beating.stop());
}
