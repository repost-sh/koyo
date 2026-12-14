//! A phone whose host was set up again (`docs/remote.md` 4: removed is for good, so a host that
//! comes back is a new device): its gateway wiped and started again at the address and port it
//! had, under a new key. The phone says so, not that the network is down; the host's new code
//! gives it the host's new pool and nothing of the one it held, never read as the host joining
//! the pool held; and with no host to tell, it still leaves.

use std::collections::BTreeSet;

use koyo_gateway_control::{Client, DeviceId};
use koyo_phone::{DeviceState, State};

use super::{TestPhone, started};

/// How `device` stands in `state`; `None` when it isn't listed.
fn standing(state: &State, device: DeviceId) -> Option<DeviceState> {
    let State::Member { devices, .. } = state else {
        return None;
    };
    (devices.iter())
        .find(|listed| listed.key == device)
        .map(|listed| listed.state.clone())
}

/// The devices `state` lists.
fn listed(state: &State) -> BTreeSet<DeviceId> {
    match state {
        State::Member { devices, .. } => devices.iter().map(|device| device.key).collect(),
        State::Alone | State::Removed => BTreeSet::new(),
    }
}

#[test]
fn the_new_code_of_a_host_set_up_again_gives_the_phone_its_pool_alone() {
    let host = started("mini");
    let phone = TestPhone::new();
    phone.join(&host);
    let before = host.device().unwrap();
    phone.until_state("the host connected", |state| {
        standing(state, before) == Some(DeviceState::Connected)
    });

    host.set_up_again(host.port().unwrap()).unwrap();
    let after = host.device().unwrap();
    assert_ne!(after, before, "the host kept its key");
    phone.until_state("the host shown set up again", |state| {
        standing(state, before) == Some(DeviceState::SetUpAgain)
    });
    let State::Member { joins: was, .. } = phone.phone().state() else {
        panic!("the phone left its pool before joining again");
    };
    phone.join(&host);
    phone.until_state("the host connected under its new key", |state| {
        if let State::Member { joins, .. } = state {
            assert!(
                *joins != was || standing(state, after).is_none(),
                "the host's new key was listed under the joins before this one, as a device joining"
            );
        }
        standing(state, after) == Some(DeviceState::Connected)
    });
    let me = phone.phone().device();
    assert_eq!(
        listed(&phone.phone().state()),
        BTreeSet::from([me, after]),
        "the phone lists more than the pool it joined"
    );
}

#[test]
fn a_phone_with_no_host_to_tell_leaves_and_the_host_keeps_it_listed() {
    let host = started("mini");
    let phone = TestPhone::new();
    phone.join(&host);
    let device = host.device().unwrap();
    phone.until_state("the host connected", |state| {
        standing(state, device) == Some(DeviceState::Connected)
    });
    let port = host.port().unwrap();
    host.stop_gateway().unwrap();
    phone.until_state("the host offline", |state| {
        standing(state, device) == Some(DeviceState::Offline)
    });

    let me = phone.phone().device();
    phone.phone().remove(me).unwrap();
    assert_eq!(phone.phone().state(), State::Removed);
    assert!(
        !phone.root.join("phone").join("pool.json").exists(),
        "the phone kept the pool it left"
    );

    host.start_gateway(port).unwrap();
    let members = Client::connect(&host.gateway_dir())
        .unwrap()
        .pool()
        .unwrap();
    assert!(
        members.iter().any(|member| member.device == me),
        "the host no longer lists the phone, though nothing could tell it"
    );
}
