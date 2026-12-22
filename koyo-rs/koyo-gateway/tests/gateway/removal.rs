//! A removed device is cut off (DESIGN 1.7): the change that removes it reaches it first on its
//! exchange; then each of its connections gets a GOAWAY and is let go within
//! `koyo_rpc::serve::ENDS_WITHIN`, and the connections the gateway opened to the daemons for it
//! end with them; and its next handshake is refused with `certificate_revoked`.

use std::io::Read as _;
use std::time::{Duration, Instant};

use koyo_gateway_control::Signer as _;
use koyo_rpc::serve::ENDS_WITHIN;
use koyo_rpc::tls::DialError;

use super::by_hand::{Device, Heard};
use super::{Host, wait_until};

/// How long past [`ENDS_WITHIN`] a connection let go may take to be seen ending.
const SLACK: Duration = Duration::from_secs(1);

#[test]
fn removing_a_device_ends_its_connections_and_its_daemon_streams_and_refuses_it() {
    let (alpha, daemon) = Host::forwarding("alpha", "koyo.term.v1");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let phone = Device::new();
    phone.join(&alpha);
    let exchange = phone.exchange(&alpha);
    exchange.opening(false);
    let call = std::thread::spawn({
        let channel = exchange.channel.clone();
        move || {
            koyo_rpc::runtime().unwrap().block_on(super::door::called(
                channel,
                "/koyo.term.v1.TermService/Watch",
            ))
        }
    });
    let mut upstream = daemon.next();
    wait_until("the phone in both pools", || {
        [&alpha, &beta]
            .iter()
            .all(|host| host.member(phone.device()).is_some())
    });

    let removed = Instant::now();
    beta.client().remove(phone.device()).unwrap();
    let told = loop {
        match exchange.next() {
            Heard::Pool(change) if change.is_removed(&phone.device()) => break true,
            Heard::Ended(_) => break false,
            Heard::Pool(_) | Heard::Records { .. } | Heard::AppStarted => {}
        }
    };
    assert!(
        told,
        "the phone wasn't told of its removal before its exchange ended"
    );
    upstream
        .set_read_timeout(Some(ENDS_WITHIN + SLACK + SLACK))
        .unwrap();
    let mut rest = Vec::new();
    upstream.read_to_end(&mut rest).unwrap();
    let ended = koyo_rpc::runtime()
        .unwrap()
        .block_on(koyo_rpc::call::within(
            ENDS_WITHIN + SLACK,
            exchange.ended.wait(),
        ));
    assert!(ended.is_ok(), "alpha kept the removed phone's connection");
    assert!(
        removed.elapsed() < ENDS_WITHIN + SLACK + SLACK,
        "the phone's connections ended {:?} after its removal",
        removed.elapsed()
    );
    let _ = call.join();
    assert!(
        matches!(phone.dial(&alpha), Err(DialError::Revoked)),
        "alpha took the removed phone's next handshake"
    );
    assert!(alpha.member(phone.device()).is_none());
}
