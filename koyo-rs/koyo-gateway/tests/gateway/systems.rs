//! The system each device says in its entry (`docs/cloud.md` 3.1): kept by the pool while the
//! device is away, passed on to a device that joins, and said by a member whose entry is from
//! before devices said their system as its gateway next starts.

use std::net::SocketAddr;

use koyo_gateway_control::{DeviceId, Entry, KeyPair, Pool, Signer as _, System};

use super::{Host, wait_until};

/// The pool `host` keeps in its file.
fn saved(host: &Host) -> Pool {
    serde_json::from_str(&std::fs::read_to_string(host.dir.pool()).unwrap()).unwrap()
}

/// The system `host` lists `device` with, and whether it lists it connected.
fn listed(host: &Host, device: DeviceId) -> (Option<System>, bool) {
    let member = host.member(device).unwrap();
    (member.system, member.connected)
}

#[test]
fn a_members_system_is_kept_while_it_is_away_and_reaches_a_device_that_joins_then() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let key = beta.device();
    assert_eq!(listed(&alpha, key), (Some(System::THIS), true));

    beta.stop();
    wait_until("alpha sees beta away", || !listed(&alpha, key).1);
    assert_eq!(listed(&alpha, key), (Some(System::THIS), false), "kept while away");
    assert_eq!(
        saved(&alpha).member(&key).and_then(Entry::system),
        Some(System::THIS),
        "and in the pool's file"
    );

    let gamma = Host::start("gamma");
    gamma.join(&alpha);
    assert_eq!(
        listed(&gamma, key),
        (Some(System::THIS), false),
        "a device that joined while beta was away knows its system"
    );
}

#[test]
fn a_member_whose_entry_is_from_before_systems_says_its_system_as_its_gateway_next_starts() {
    let alpha = Host::still("alpha");
    let beta = Host::still("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let (key, ports) = (beta.device(), [alpha.address().port(), beta.address().port()]);
    let own = saved(&beta).member(&key).cloned().unwrap();
    beta.stop();
    alpha.stop();
    let before = before_systems(&beta, &own);
    for host in [&alpha, &beta] {
        keep_instead(host, key, &before);
    }

    alpha.launch(ports[0]);
    assert_eq!(listed(&alpha, key), (None, false), "beta's entry says no system");
    beta.launch(ports[1]);
    wait_until("alpha hears beta's system", || {
        listed(&alpha, key) == (Some(System::THIS), true)
    });
    let renewed = saved(&alpha).member(&key).cloned().unwrap();
    assert_eq!(renewed.system(), Some(System::THIS));
    assert!(renewed.at() > before.at(), "said later than the entry it replaces");
    assert_eq!(saved(&beta).member(&key), Some(&renewed), "beta's own word");
}

/// `entry`, `host`'s word on itself, as its gateway signed it before devices said their system:
/// its message the label, the key, the time, the address and the name, with no system.
fn before_systems(host: &Host, entry: &Entry) -> Entry {
    let key = KeyPair::from_pkcs8(&std::fs::read(host.dir.key()).unwrap()).unwrap();
    let Some(SocketAddr::V4(address)) = entry.address() else {
        panic!("a test's gateway listens on loopback's IPv4 address");
    };
    let mut message = b"koyo pool entry\0".to_vec();
    message.extend_from_slice(key.device().as_bytes());
    message.extend_from_slice(&entry.at().to_be_bytes());
    message.push(4);
    message.extend_from_slice(&address.ip().octets());
    message.extend_from_slice(&address.port().to_be_bytes());
    message.extend_from_slice(entry.name().as_str().as_bytes());
    let before = serde_json::json!({
        "name": entry.name(),
        "address": entry.address(),
        "at": entry.at(),
        "signature": key.sign(&message),
    });
    let before: Entry = serde_json::from_value(before).unwrap();
    assert!(before.holds_for(&key.device(), &|_| true));
    before
}

/// Makes the pool `host` keeps, stopped, hold `entry` for `device` instead of what it held.
fn keep_instead(host: &Host, device: DeviceId, entry: &Entry) {
    let path = host.dir.pool();
    let mut pool: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    pool["added"][device.to_string()] = serde_json::to_value(entry).unwrap();
    std::fs::write(&path, pool.to_string()).unwrap();
}
