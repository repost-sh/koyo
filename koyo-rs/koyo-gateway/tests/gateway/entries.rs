//! What a device's word can't do to a host's pool: put an address off the network in it, which
//! the gateway would call, or fill it past the most keys a pool holds, which ends the exchange
//! that said it.

use std::net::SocketAddr;

use koyo_gateway_control::{DeviceId, MAX_KEYS, Pool, Signer as _};
use koyo_pool_api::convert::refused;
use koyo_pool_api::failure::ErrorCode;

use super::by_hand::{Device, Heard};
use super::{Host, wait_until};

/// An address the loopback network the tests' gateways run on doesn't admit.
fn elsewhere() -> SocketAddr {
    "192.0.2.1:6278".parse().unwrap()
}

/// The pool `host` keeps in its file.
fn saved(host: &Host) -> Pool {
    serde_json::from_str(&std::fs::read_to_string(host.dir.pool()).unwrap()).unwrap()
}

#[test]
fn an_entry_whose_address_is_off_the_network_is_refused() {
    let alpha = Host::start("alpha");
    let outsider = Device::listening_at(elsewhere());
    let code = alpha.code();
    let refused_join = outsider.join_at(code.address, code.secret);
    assert!(
        refused_join.is_err(),
        "a device listening off the network joined: {refused_join:?}"
    );
    assert_eq!(alpha.members().len(), 1);

    let phone = Device::new();
    phone.join(&alpha);
    let exchange = phone.exchange(&alpha);
    exchange.opening(false);
    exchange.send_pool(Pool::of_one(
        phone.device(),
        phone.says(Some(elsewhere()), 2),
    ));
    exchange.send_pool(Pool::of_one(phone.device(), phone.says(None, 3)));
    wait_until("alpha takes the phone's later word", || {
        saved(&alpha)
            .member(&phone.device())
            .is_some_and(|entry| entry.at() == 3)
    });
    assert!(
        alpha
            .members()
            .iter()
            .all(|member| member.address != Some(elsewhere())),
        "alpha took an address off the network"
    );
}

/// A pool of `count` made-up devices, every one removed.
fn removals(count: usize) -> Pool {
    let mut pool = Pool::default();
    for n in 0..count {
        let mut key = [0xee; 32];
        key[..8].copy_from_slice(&n.to_le_bytes());
        assert!(!pool.remove(DeviceId::from_bytes(key)).unwrap().is_empty());
    }
    pool
}

#[test]
fn a_merge_past_the_most_keys_is_refused_whole_and_its_exchange_ended() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    phone.join(&alpha);
    assert_eq!(saved(&alpha).keys(), 2);
    let exchange = phone.exchange(&alpha);
    exchange.opening(false);
    exchange.send_pool(removals(MAX_KEYS - 1));
    let ended = loop {
        if let Heard::Ended(ended) = exchange.next() {
            break ended;
        }
    };
    let status = ended.expect_err("alpha kept an exchange whose merge it couldn't take");
    assert_eq!(refused(&status).code, ErrorCode::PoolFull);
    assert_eq!(
        saved(&alpha).keys(),
        2,
        "alpha took some of a merge too big to take"
    );

    let again = phone.exchange(&alpha);
    again.opening(false);
    again.send_pool(removals(MAX_KEYS - 2));
    wait_until("alpha takes a merge that fills it", || {
        saved(&alpha).keys() == MAX_KEYS
    });
    assert!(alpha.member(phone.device()).is_some());
}
