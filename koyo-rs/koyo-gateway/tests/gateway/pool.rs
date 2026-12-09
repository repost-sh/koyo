//! The pool across gateways (`docs/remote.md` 4): joining merges two pools, a removal reaches
//! every gateway and closes the removed device's connections, a removed key stays out, a
//! removal that can't be saved changes nothing, and a member that moves is found where it is.

use std::io::Read as _;

use koyo_gateway_control::framing;
use koyo_gateway_control::{
    ClientError, ControlMessage, DialError, Failure, Intent, Refusal, Service, Signer as _,
};

use super::by_hand::Device;
use super::{Beating, Host, WAIT, free_port, joined_by_code, ping, wait_until};

/// Whether every host of `hosts` counts `count` members and is connected to every other.
fn agree(hosts: &[&Host], count: usize) -> bool {
    hosts.iter().all(|host| {
        host.members().len() == count
            && hosts
                .iter()
                .filter(|other| other.dir != host.dir)
                .all(|other| host.connected_to(other))
    })
}

#[test]
fn joining_merges_two_pools() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    let gamma = Host::start("gamma");
    assert_eq!(beta.join(&alpha).members, 2);
    wait_until("alpha and beta agree", || agree(&[&alpha, &beta], 2));
    assert_eq!(gamma.members().len(), 1);

    let joined = gamma.join(&alpha);
    assert_eq!(
        joined.members, 3,
        "the join didn't bring alpha's whole pool"
    );
    assert!(joined.joined, "gamma wasn't told it joined");
    wait_until("all three agree, each connected to both others", || {
        agree(&[&alpha, &beta, &gamma], 3)
    });
    let names: Vec<String> = beta
        .members()
        .into_iter()
        .map(|member| member.name)
        .collect();
    assert_eq!(names.len(), 3);
    for name in ["alpha", "beta", "gamma"] {
        assert!(
            names.iter().any(|known| known == name),
            "beta doesn't know {name}"
        );
    }
}

#[test]
fn a_removal_reaches_every_gateway_and_closes_a_live_devices_connections() {
    let (alpha, terminals) = Host::serving("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    wait_until("alpha and beta agree", || agree(&[&alpha, &beta], 2));

    let phone = Device::new();
    let control = phone.join(&alpha);
    let beating = Beating::on(&control);
    let (mut pipe, admitted) =
        phone.call(alpha.address(), Intent::Service(Service::Terminals), None);
    assert!(admitted.is_ok());
    let mut served = terminals.next();
    pipe.set_read_timeout(Some(WAIT)).unwrap();
    served.set_read_timeout(Some(WAIT)).unwrap();
    ping(&mut pipe, &mut served);
    wait_until("the phone in both pools", || {
        [&alpha, &beta]
            .iter()
            .all(|host| host.member(phone.device()).is_some())
    });

    assert!(
        beating.is_running(),
        "the phone stopped beating before its removal"
    );
    beta.client().remove(phone.device()).unwrap();
    let ended = loop {
        match framing::read::<ControlMessage>(&control) {
            Ok(ControlMessage::Merge(change)) if change.is_removed(&phone.device()) => {
                panic!("alpha told the phone of its removal before closing its connections");
            }
            Ok(_) => {}
            Err(error) => break error,
        }
    };
    assert!(
        !ended.is_timeout(),
        "alpha kept the removed phone's control connection: {ended}"
    );
    assert_eq!(
        pipe.read(&mut [0u8; 16]).unwrap(),
        0,
        "alpha kept the removed phone's service connection open"
    );
    assert_eq!(served.read(&mut [0u8; 16]).unwrap(), 0);
    beating.stop();
    assert!(alpha.member(phone.device()).is_none());
}

#[test]
fn a_removal_that_cant_be_saved_fails_and_changes_nothing() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    let beta_key = beta.device();
    let blocking = alpha.dir.pool().with_extension("json.new");
    std::fs::create_dir(&blocking).unwrap();
    let removed = alpha.client().remove(beta_key);
    assert!(
        matches!(removed, Err(ClientError::Failed(Failure::Failed(_)))),
        "a removal that couldn't be saved was answered {removed:?}"
    );
    assert!(
        alpha.member(beta_key).is_some(),
        "alpha holds a pool it didn't save"
    );
    std::fs::remove_dir(&blocking).unwrap();
    alpha.client().remove(beta_key).unwrap();
    assert!(alpha.member(beta_key).is_none());
}

#[test]
fn a_removed_key_cannot_rejoin() {
    let alpha = Host::start("alpha");
    let phone = Device::new();
    let first = alpha.code();
    let (control, joined) = phone.call(alpha.address(), phone.control(), Some(first.secret));
    assert!(joined.is_ok_and(|dialed| joined_by_code(&dialed)));
    drop(control);
    alpha.client().remove(phone.device()).unwrap();
    let second = alpha.code();
    let (_stream, again) = phone.call(alpha.address(), phone.control(), Some(second.secret));
    assert!(
        matches!(again, Err(DialError::Refused(Refusal::Removed))),
        "a removed key came back with a new code: {again:?}"
    );
    let stranger = Device::new();
    let (_stream, other) = stranger.call(alpha.address(), stranger.control(), Some(second.secret));
    assert!(
        other.is_ok_and(|dialed| joined_by_code(&dialed)),
        "the removed key spent the code it presented"
    );
}

#[test]
fn a_member_that_moves_is_found_at_its_new_address() {
    let alpha = Host::start("alpha");
    let beta = Host::start("beta");
    beta.join(&alpha);
    alpha.linked(&beta);
    let beta_key = beta.device();
    let old = beta.address();
    let new_port = free_port();
    assert_ne!(new_port, old.port());
    beta.stop();
    beta.launch(new_port);
    assert_eq!(beta.address().port(), new_port);
    wait_until("alpha sees beta at its new port, connected", || {
        alpha.member(beta_key).is_some_and(|member| {
            member.connected && member.address.is_some_and(|at| at.port() == new_port)
        })
    });
}
