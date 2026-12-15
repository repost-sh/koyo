use gpui_kit::TestAppContext;
use koyo_gateway_control::{DeviceId, GatewayDir, Listening, Member, Snapshot, Status, System};

use super::{members_of, take};
use crate::hosts::{Hosts, Own};
use crate::remote_access::stand_in::this_build;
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
        system: System::MacOs,
        build: this_build().unwrap(),
        connected: true,
        this_device: this,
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
        code: None,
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
            system: System::Linux,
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
        hosts.get(&HostId::Member(device(2))).map(crate::hosts::Host::system),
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

#[gpui_kit::test]
fn a_gateway_on_no_network_names_no_device_and_lists_no_hosts_but_shows_who_left_the_pool(
    cx: &mut TestAppContext,
) {
    cx.update(crate::test_support::init);
    let dir = GatewayDir::at("/nowhere/gateway");
    let pool = vec![member(1, "Studio", true, true), member(4, "Laptop", true, false)];
    let (laptop, removed) = (HostId::Member(device(4)), HostId::Member(device(2)));
    let shown = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let hosts = Hosts::global(cx);
            let ids: Vec<HostId> = hosts.all().map(crate::hosts::Host::id).collect();
            let left = [&laptop, &removed].map(|host| hosts.left_pool(host));
            (ids, hosts.this().name().to_owned(), left)
        })
    };
    cx.update(|cx| take(&dir, Some(&snapshot(pool.clone())), cx));
    let on = (vec![HostId::This, laptop], "Studio".to_owned(), [false, true]);
    assert_eq!(shown(cx), on);

    let mut off = snapshot(pool);
    off.status.listening = Listening::Off;
    cx.update(|cx| take(&dir, Some(&off), cx));
    let off = (vec![HostId::This], "This Mac".to_owned(), [false, true]);
    assert_eq!(shown(cx), off, "remote access off: no members, and the pool as it stands");
}
