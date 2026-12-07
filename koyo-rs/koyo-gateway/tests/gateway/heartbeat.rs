//! The heartbeat (`docs/remote.md` 5.3): a peer that falls silent on its control connection, as a
//! suspended phone does, has its service connections closed; and a peer that stops reading
//! holds up no one else's beats, and is let go.

use std::io::{Read as _, Write as _};
use std::time::Duration;

use koyo_gateway_control::{Ask, ControlMessage, Intent, Pool, Service, Signer as _, framing};

use super::by_hand::Device;
use super::{Beating, Host, WAIT, joined_by_code, ping, wait_until};

#[test]
fn a_peer_that_misses_the_heartbeat_has_its_service_connections_closed() {
    let (alpha, terminals) = Host::serving("alpha");
    let phone = Device::new();
    let control = phone.join(&alpha);
    let beating = Beating::on(&control);

    let (mut pipe, admitted) =
        phone.call(alpha.address(), Intent::Service(Service::Terminals), None);
    assert!(admitted.is_ok_and(|dialed| !joined_by_code(&dialed)));
    let mut served = terminals.next();
    pipe.set_read_timeout(Some(WAIT)).unwrap();
    served.set_read_timeout(Some(WAIT)).unwrap();
    ping(&mut pipe, &mut served);

    assert!(beating.stop());
    assert_eq!(
        pipe.read(&mut [0u8; 16]).unwrap(),
        0,
        "the silent phone's service connection stayed open"
    );
    assert_eq!(
        served.read(&mut [0u8; 16]).unwrap(),
        0,
        "the service's end stayed open"
    );
    wait_until("alpha drops the silent phone's control connection", || {
        alpha
            .member(phone.device())
            .is_some_and(|member| !member.connected)
    });
    drop(control);
}

/// A pool of `count` devices of the test's own, each entry signed by its device.
fn many(count: usize) -> Pool {
    let mut pool = Pool::default();
    for _ in 0..count {
        let device = Device::new();
        assert!(
            !pool
                .see(device.device(), device.says(None, 1), &|_| true)
                .unwrap()
                .is_empty()
        );
    }
    pool
}

#[test]
fn a_peer_that_stops_reading_holds_up_no_one_else_and_is_let_go() {
    let (alpha, terminals) = Host::serving("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let mut pipe = beta
        .client()
        .open(alpha.device(), Service::Terminals)
        .unwrap();
    let mut served = terminals.next();
    pipe.set_read_timeout(Some(WAIT)).unwrap();
    served.set_read_timeout(Some(WAIT)).unwrap();
    ping(&mut pipe, &mut served);

    let phone = Device::new();
    let control = phone.join(&alpha);
    framing::write(&control, &ControlMessage::Merge(many(1000))).unwrap();
    wait_until("alpha takes the phone's devices in", || {
        alpha.members().len() == 1003
    });
    control
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let trickle = std::thread::spawn({
        let mut control = control.try_clone().unwrap();
        move || {
            let mut chunk = vec![0u8; 32 * 1024];
            while control.read(&mut chunk).is_ok_and(|read| read > 0) {
                std::thread::park_timeout(Duration::from_millis(100));
            }
        }
    });
    let mut asked = 0u32;
    while asked < 1_000_000
        && framing::write(
            &control,
            &ControlMessage::Ask {
                id: asked,
                ask: Ask::Pool,
            },
        )
        .is_ok()
    {
        asked += 1;
    }

    ping(&mut pipe, &mut served);
    served.write_all(b"pong").unwrap();
    let mut pong = [0u8; 4];
    pipe.read_exact(&mut pong).unwrap();
    assert_eq!(&pong, b"pong");
    assert!(
        beta.connected_to(&alpha) && alpha.connected_to(&beta),
        "a phone that stopped reading cost beta its connection to alpha"
    );
    wait_until("alpha lets the phone go", || {
        alpha
            .member(phone.device())
            .is_some_and(|member| !member.connected)
    });
    drop(control);
    trickle.join().unwrap();
}
