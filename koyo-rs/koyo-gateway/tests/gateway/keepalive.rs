//! A silent peer (DESIGN 1.2, 1.6): the gateway pings a connection once it's idle for its
//! keepalive, and a peer that doesn't answer within half of it is gone, its connection ended,
//! with no beat of Koyo's own. A relay between the two that stops passing bytes on, as a network
//! that drops a machine does, keeps both sockets open.

use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use koyo_gateway_control::Signer as _;

use super::by_hand::Device;
use super::{Feed, Host, member_in};

/// The gateway's keepalive in this test.
const KEEPALIVE: Duration = Duration::from_millis(600);

/// A relay on loopback to `to`, for one connection, which passes bytes on both ways until paused.
struct Relay {
    address: SocketAddr,
    paused: Arc<AtomicBool>,
}

impl Relay {
    fn to(to: SocketAddr) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let paused = Arc::new(AtomicBool::new(false));
        let pausing = Arc::clone(&paused);
        std::thread::spawn(move || {
            let (caller, _) = listener.accept().unwrap();
            let host = TcpStream::connect(to).unwrap();
            for (from, into) in [
                (caller.try_clone().unwrap(), host.try_clone().unwrap()),
                (host, caller),
            ] {
                let paused = Arc::clone(&pausing);
                std::thread::spawn(move || pass(from, into, &paused));
            }
        });
        Relay { address, paused }
    }

    /// Stops passing bytes on, both ways, with both connections kept open.
    fn pause(&self) {
        self.paused.store(true, Ordering::Release);
    }
}

/// Passes what `from` reads on to `into` until `paused`, then reads and passes nothing more.
fn pass(mut from: TcpStream, mut into: TcpStream, paused: &AtomicBool) {
    from.set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    let mut buffer = [0u8; 16 * 1024];
    while !paused.load(Ordering::Acquire) {
        match from.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                if paused.load(Ordering::Acquire) || into.write_all(&buffer[..read]).is_err() {
                    break;
                }
            }
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
    }
    std::thread::park();
    drop((from, into));
}

#[test]
fn a_peer_behind_a_paused_relay_is_gone_within_the_keepalive() {
    let mut alpha = Host::new("alpha");
    alpha.keepalive = Some(KEEPALIVE);
    alpha.launch(0);
    let phone = Device::new();
    phone.join(&alpha);
    let relay = Relay::to(alpha.address());
    let exchange = phone.exchange_through(relay.address, alpha.device());
    exchange.opening(false);
    let mut feed = Feed::of(&alpha);
    feed.until("the phone connected", |snapshot| {
        member_in(snapshot, phone.device()).is_some_and(|member| member.connected)
    });

    relay.pause();
    let paused = Instant::now();
    feed.until("the phone gone", |snapshot| {
        member_in(snapshot, phone.device()).is_some_and(|member| !member.connected)
    });
    let gone = paused.elapsed();
    assert!(
        gone < KEEPALIVE * 3,
        "a silent phone was taken for gone {gone:?} after it fell silent"
    );
}
