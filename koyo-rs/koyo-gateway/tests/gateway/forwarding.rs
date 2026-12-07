//! Service connections (`docs/remote.md` 5.3): a local client's connection to another host's
//! service, forwarded through both gateways, byte for byte, each way closing on its own, and
//! read from the service only as fast as the client takes it.

use std::io::{ErrorKind, Read as _, Write as _};
use std::net::Shutdown;
use std::sync::mpsc::channel;
use std::time::Duration;

use koyo_gateway_control::Service;

use super::{Host, WAIT, ping};

/// What the service sends in the backpressure test: far more than every buffer between it and
/// the client holds.
const TOTAL: usize = 64 << 20;
/// More than every buffer between the service and the client holds: the two Unix sockets', the
/// two gateways' copies and the loopback TCP connection's, grown to their largest.
const IN_FLIGHT: usize = 16 << 20;
/// How long the service's writes may make no progress before it counts as held back.
const HELD: Duration = Duration::from_secs(1);

fn byte_at(offset: usize) -> u8 {
    (offset % 251) as u8
}

#[test]
fn a_service_connection_is_forwarded_end_to_end() {
    let (alpha, terminals) = Host::serving("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let mut pipe = beta
        .client()
        .open(alpha.device(), Service::Terminals)
        .unwrap();
    let mut served = terminals.next();
    pipe.set_read_timeout(Some(WAIT)).unwrap();
    served.set_read_timeout(Some(WAIT)).unwrap();
    ping(&mut pipe, &mut served);
    let mut got = [0u8; 4];
    served.write_all(b"pong").unwrap();
    pipe.read_exact(&mut got).unwrap();
    assert_eq!(&got, b"pong");

    pipe.shutdown(Shutdown::Write).unwrap();
    assert_eq!(
        served.read(&mut got).unwrap(),
        0,
        "the client's end didn't arrive"
    );
    served.write_all(b"bye").unwrap();
    let mut bye = [0u8; 3];
    pipe.read_exact(&mut bye).unwrap();
    assert_eq!(&bye, b"bye", "the other way closed with the first");
    drop(served);
    assert_eq!(pipe.read(&mut got).unwrap(), 0);
}

#[test]
fn a_service_is_read_only_as_fast_as_the_client_takes_it() {
    let (alpha, terminals) = Host::serving("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let mut pipe = beta
        .client()
        .open(alpha.device(), Service::Terminals)
        .unwrap();
    let mut served = terminals.next();
    let (reports, report) = channel();
    let sender = std::thread::spawn(move || {
        served.set_write_timeout(Some(HELD)).unwrap();
        let mut sent = 0;
        let mut held_at = None;
        while sent < TOTAL {
            let piece: Vec<u8> = (sent..(sent + 64 * 1024).min(TOTAL)).map(byte_at).collect();
            match served.write(&piece) {
                Ok(written) => sent += written,
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    if held_at.is_none() {
                        held_at = Some(sent);
                        reports.send(sent).unwrap();
                        served.set_write_timeout(None).unwrap();
                    }
                }
                Err(error) => panic!("the service's write failed: {error}"),
            }
        }
        held_at
    });
    let held_at = report
        .recv_timeout(WAIT)
        .expect("the service sent everything with no one reading");
    assert!(
        held_at <= IN_FLIGHT,
        "{held_at} bytes left the service before the client read any"
    );

    let mut received = 0;
    let mut buffer = vec![0u8; 256 * 1024];
    while received < TOTAL {
        let read = pipe.read(&mut buffer).unwrap();
        assert_ne!(read, 0, "the stream ended at {received} bytes");
        for (at, byte) in buffer[..read].iter().enumerate() {
            assert_eq!(
                *byte,
                byte_at(received + at),
                "byte {} differs",
                received + at
            );
        }
        received += read;
    }
    assert_eq!(sender.join().unwrap(), Some(held_at));
}
