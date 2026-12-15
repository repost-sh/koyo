//! Callers that haven't proven a member's key are bounded (DESIGN 1.3): at most 64 connections
//! are mid-handshake or a stranger's at once, one more dropped as it's taken, and a handshake
//! that doesn't end within 10 seconds is let go.

use std::io::{ErrorKind, Read as _};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use koyo_rpc::tls::HANDSHAKE_WITHIN;

use super::Host;
use super::by_hand::Device;

/// How many connections may be mid-handshake at once.
const HANDSHAKES: usize = 64;

/// Whether `stream` was closed by the other end within `wait`.
fn closed_within(stream: &mut TcpStream, wait: Duration) -> bool {
    stream
        .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
        .unwrap();
    match stream.read(&mut [0u8; 1]) {
        Ok(read) => read == 0,
        Err(error) => !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
    }
}

#[test]
fn sixty_four_callers_in_their_handshake_at_once_and_ten_seconds_each() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    let address = alpha.address();
    let silent: Vec<TcpStream> = (0..HANDSHAKES)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    let opened = Instant::now();
    let mut one_more = TcpStream::connect(address).unwrap();
    assert!(
        closed_within(&mut one_more, Duration::from_secs(5)),
        "a caller past the 64 in their handshake was taken"
    );
    assert!(
        phone.dial(&alpha).is_err(),
        "a handshake went on while 64 were under way"
    );
    for mut stream in silent {
        let left = (HANDSHAKE_WITHIN + Duration::from_secs(5)).saturating_sub(opened.elapsed());
        assert!(
            closed_within(&mut stream, left),
            "a silent caller outlived its handshake's time"
        );
    }
    assert!(
        opened.elapsed() >= HANDSHAKE_WITHIN.saturating_sub(Duration::from_millis(500)),
        "silent callers were let go after {:?}",
        opened.elapsed()
    );
    assert!(
        phone.dial(&alpha).is_ok(),
        "a member's handshake failed once the 64 were let go"
    );
}
