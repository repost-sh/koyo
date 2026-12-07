use std::sync::mpsc::sync_channel;

use koyo_gateway_control::{Behind, DeviceId, GatewayDir, Listening, Member, Snapshot, Status};

use super::{members_of, wait};
use crate::blocking::in_test;
use crate::hosts::{Backoff, Hosts, Own};
use crate::place::HostId;

fn device(byte: u8) -> DeviceId {
    DeviceId::from_bytes([byte; 32])
}

/// A member of the pool called `name`: a host when it has an address, this device when `this`.
fn member(byte: u8, name: &str, host: bool, this: bool) -> Member {
    Member {
        device: device(byte),
        name: name.to_owned(),
        address: host.then(|| "127.0.0.1:6278".parse().unwrap()),
        connected: true,
        this_device: this,
        behind: None,
    }
}

fn snapshot(members: Vec<Member>) -> Snapshot {
    Snapshot {
        status: Status {
            device: device(1),
            name: "Studio".into(),
            listening: Listening::Absent,
            stay_awake: None,
        },
        members,
        joins: 0,
    }
}

#[test]
fn the_registry_takes_the_pools_hosts_but_this_device_and_a_phone_and_drops_one_removed() {
    let dir = GatewayDir::at("/nowhere/gateway");
    let mut hosts = Hosts::new(Own::default());
    let ids = |hosts: &Hosts| hosts.all().map(crate::hosts::Host::id).collect::<Vec<_>>();
    let pool = snapshot(vec![
        member(1, "Studio", true, true),
        member(2, "Box", true, false),
        member(3, "Phone", false, false),
        member(4, "Laptop", true, false),
    ]);
    hosts.name_this(Some(pool.status.name.clone()));
    hosts.set_members(members_of(&pool, &dir));
    assert_eq!(
        ids(&hosts),
        [HostId::This, HostId::Member(device(2)), HostId::Member(device(4))],
        "a phone is no host, and this device is this machine"
    );
    assert_eq!(hosts.this().name(), "Studio", "as the gateway calls this device");

    let behind = Behind::ThatDevice {
        needs: "1.9".parse().unwrap(),
    };
    let mut laptop = member(4, "Laptop", true, false);
    laptop.behind = Some(behind.clone());
    let removed = snapshot(vec![member(1, "Studio", true, true), laptop]);
    hosts.set_members(members_of(&removed, &dir));
    assert_eq!(ids(&hosts), [HostId::This, HostId::Member(device(4))]);
    let state = hosts.get(&HostId::Member(device(4))).and_then(crate::hosts::Host::behind);
    assert_eq!(state, Some(&behind), "how it stands is the host's, beside its link");

    hosts.name_this(None);
    hosts.set_members(Vec::new());
    assert_eq!(ids(&hosts), [HostId::This], "remote access off: no members");
    assert_eq!(hosts.this().name(), "This Mac");
}

#[test]
fn the_gateway_is_reached_at_once_when_remote_access_is_read_as_on_and_the_waits_start_over() {
    let (look, asked) = sync_channel(1);
    let mut backoff = Backoff::default();
    look.try_send(()).unwrap();
    assert!(in_test(|may| wait(&asked, &mut backoff, may)));
    assert_eq!(backoff.next(), Backoff::FIRST, "the waits start over");

    drop(look);
    assert!(
        !in_test(|may| wait(&asked, &mut backoff, may)),
        "the app stopped listening"
    );
}
