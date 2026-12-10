use koyo_gateway_control::{DeviceId, GatewayDir, Listening, Member, Snapshot, Status, System};

use super::{members_of, pool_of};
use crate::hosts::{Hosts, Own};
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
        system: None,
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
        admitted: Vec::new(),
    }
}

#[test]
fn the_registry_takes_the_pools_hosts_but_this_device_and_a_phone_and_drops_one_removed() {
    let dir = GatewayDir::at("/nowhere/gateway");
    let mut hosts = Hosts::new(Own::default());
    let ids = |hosts: &Hosts| hosts.all().map(crate::hosts::Host::id).collect::<Vec<_>>();
    let pool = snapshot(vec![
        member(1, "Studio", true, true),
        Member {
            system: Some(System::Linux),
            connected: false,
            ..member(2, "Box", true, false)
        },
        member(3, "Phone", false, false),
        member(4, "Laptop", true, false),
    ]);
    hosts.name_this(Some((pool.status.device, pool.status.name.clone())));
    hosts.set_members(members_of(&pool, &dir));
    assert_eq!(
        ids(&hosts),
        [HostId::This, HostId::Member(device(2)), HostId::Member(device(4))],
        "a phone is no host, and this device is this machine"
    );
    assert_eq!(hosts.this().name(), "Studio", "as the gateway calls this device");
    assert_eq!(
        hosts.get(&HostId::Member(device(2))).and_then(crate::hosts::Host::system),
        Some(System::Linux),
        "as the pool keeps it while the member is away"
    );

    let removed = snapshot(vec![member(1, "Studio", true, true), member(4, "Laptop", true, false)]);
    hosts.set_members(members_of(&removed, &dir));
    assert_eq!(ids(&hosts), [HostId::This, HostId::Member(device(4))]);

    hosts.name_this(None);
    hosts.set_members(Vec::new());
    assert_eq!(ids(&hosts), [HostId::This], "remote access off: no members");
    assert_eq!(hosts.this().name(), "This Mac");
}

#[test]
fn a_gateway_on_no_network_names_no_device_and_lists_no_hosts_as_remote_access_is_off() {
    let dir = GatewayDir::at("/nowhere/gateway");
    let pool = vec![member(1, "Studio", true, true), member(4, "Laptop", true, false)];
    let (this, members) = pool_of(Some(&snapshot(pool.clone())), &dir);
    assert_eq!(this, Some((device(1), "Studio".to_owned())));
    assert_eq!(members.len(), 1);

    let mut off = snapshot(pool);
    off.status.listening = Listening::Off;
    let (this, members) = pool_of(Some(&off), &dir);
    assert_eq!(this, None);
    assert!(members.is_empty(), "remote access off: no members");
}
