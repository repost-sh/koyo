//! Callers that have proven nothing (`docs/remote.md` 5.2, 5.3): only so many are in their hello
//! at once, and a gateway out of descriptors waits before it asks the system for another.

use std::io::Read as _;
use std::net::TcpStream;
use std::process::Command;
use std::time::{Duration, Instant};

use koyo_gateway_control::Intent;
use koyo_gateway_control::dial::HELLO_CALLERS;

use super::by_hand::Device;
use super::{Host, WAIT, joined_by_code, wait_until};

#[test]
fn only_so_many_callers_are_in_their_hello_at_once_and_one_more_is_dropped() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    drop(phone.join(&alpha));
    let silent: Vec<TcpStream> = (0..HELLO_CALLERS)
        .map(|_| TcpStream::connect(alpha.address()).unwrap())
        .collect();
    let mut one_more = TcpStream::connect(alpha.address()).unwrap();
    one_more.set_read_timeout(Some(WAIT / 4)).unwrap();
    let read = one_more.read(&mut [0u8; 1]);
    assert!(
        read.as_ref().is_ok_and(|read| *read == 0)
            || read
                .as_ref()
                .is_err_and(|error| error.kind() == std::io::ErrorKind::ConnectionReset),
        "a caller past {HELLO_CALLERS} in their hello was kept waiting: {read:?}"
    );
    drop(silent);
    wait_until("a member gets in again", || {
        let (_stream, called) = phone.call(alpha.address(), Intent::Control, None);
        called.is_ok_and(|dialed| !joined_by_code(&dialed))
    });
}

/// How many times `host`'s log says the system gave its listener no caller.
fn starved(host: &Host) -> usize {
    let log = host.dir.log();
    [log.clone(), log.with_extension("log.old")]
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.matches("taking a caller failed").count())
        .sum()
}

#[test]
fn a_gateway_out_of_descriptors_waits_before_it_takes_callers_again() {
    let alpha = Host::new("alpha");
    let mut limited = Command::new("/bin/sh");
    limited.args([
        "-c",
        "ulimit -n 64 && exec \"$0\" \"$@\"",
        env!("CARGO_BIN_EXE_koyo-gateway"),
    ]);
    alpha.launch_with(limited, 0);
    let address = alpha.address();
    let callers: Vec<TcpStream> = (0..60)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    wait_until("alpha runs out of descriptors", || starved(&alpha) >= 1);
    let first = Instant::now();
    wait_until("alpha runs out of descriptors twice more", || {
        starved(&alpha) >= 3
    });
    let took = first.elapsed();
    let asked = starved(&alpha);
    assert!(
        took >= Duration::from_secs(1) && asked < 10,
        "alpha asked the system for a caller {asked} times in {took:?} while out of descriptors"
    );
    drop(callers);
    let phone = Device::new();
    wait_until("alpha takes callers again", || {
        let code = alpha.code();
        let (_stream, joined) = phone.call(address, Intent::Control, Some(code.secret));
        joined.is_ok()
    });
}
