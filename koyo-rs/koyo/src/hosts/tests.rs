use std::sync::Arc;

use koyo_gateway_control::{DeviceId, Service};

use super::{Heard, Hosts, Link, Member, Own};
use crate::place::HostId;

fn member(byte: u8, name: &str) -> Member {
    Member::unreachable(DeviceId::from_bytes([byte; 32]), name)
}

fn link(hosts: &Hosts, id: &HostId) -> Option<Link> {
    hosts.get(id).and_then(super::Host::link)
}

#[test]
fn a_members_link_follows_what_its_services_connections_did() {
    let mut hosts = Hosts::new(Own::default());
    hosts.set_members(vec![member(1, "studio")]);
    let id = HostId::Member(DeviceId::from_bytes([1; 32]));
    assert_eq!(link(&hosts, &id), Some(Link::Reconnecting), "being reached");

    let steps = [
        (Service::Terminals, Heard::Up, Link::Online),
        (Service::Chats, Heard::Up, Link::Online),
        (Service::Terminals, Heard::Ended, Link::Reconnecting),
        (Service::Terminals, Heard::Failed, Link::Offline),
        (Service::Chats, Heard::Ended, Link::Offline),
        (Service::Terminals, Heard::Up, Link::Reconnecting),
        (Service::Chats, Heard::Up, Link::Online),
    ];
    for (service, word, then) in steps {
        assert!(hosts.heard(&id, service, word), "{service} {word:?} is news");
        assert_eq!(link(&hosts, &id), Some(then), "after {service} {word:?}");
    }
    assert!(!hosts.heard(&id, Service::Chats, Heard::Up), "said again, it's no news");
    assert_eq!(Link::Online.label(), None);
    assert_eq!(Link::Reconnecting.label(), Some("Reconnecting…"));
    assert_eq!(Link::Offline.label(), Some("Offline"));
}

#[test]
fn members_come_and_go_with_the_list_and_one_listed_again_keeps_its_client_and_link() {
    let mut hosts = Hosts::new(Own::default());
    hosts.set_members(vec![member(1, "studio"), member(2, "box")]);
    let (studio, boxed) = (
        HostId::Member(DeviceId::from_bytes([1; 32])),
        HostId::Member(DeviceId::from_bytes([2; 32])),
    );
    let names: Vec<&str> = hosts.all().map(super::Host::name).collect();
    assert_eq!(names, ["This Mac", "studio", "box"]);
    hosts.heard(&studio, Service::Terminals, Heard::Up);
    let client = Arc::clone(hosts.get(&studio).and_then(super::Host::terminals).unwrap());

    hosts.set_members(vec![member(1, "Studio Mac")]);
    let again = hosts.get(&studio).unwrap();
    assert_eq!(again.name(), "Studio Mac");
    assert!(Arc::ptr_eq(again.terminals().unwrap(), &client), "the same client");
    assert_eq!(again.link(), Some(Link::Online), "and its link");
    assert!(hosts.get(&boxed).is_none(), "a member no longer listed goes");
    assert_eq!(hosts.all().count(), 2);

    hosts.set_members(Vec::new());
    let ids: Vec<HostId> = hosts.all().map(super::Host::id).collect();
    assert_eq!(ids, [HostId::This]);
}

#[test]
fn this_machine_has_no_link_and_hears_nothing() {
    let mut hosts = Hosts::new(Own::default());
    assert_eq!(hosts.this().link(), None);
    assert!(!hosts.heard(&HostId::This, Service::Terminals, Heard::Failed));
    assert_eq!(hosts.this().link(), None);
    assert!(hosts.this().terminals().is_none(), "a test's machine runs no daemon");
    let stranger = HostId::Member(DeviceId::from_bytes([9; 32]));
    assert!(!hosts.heard(&stranger, Service::Terminals, Heard::Up), "no such member");
}
