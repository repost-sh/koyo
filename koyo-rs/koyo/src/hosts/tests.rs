use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::TestAppContext;
use koyo_gateway_control::{DeviceId, System};

use super::{Daemon, Heard, Hosts, Link, Member, Own, REACHING, Retry, init, set_members};
use crate::checklist::{Line, Mark};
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
        (Daemon::Terminals, Heard::Up, Link::Online),
        (Daemon::Chats, Heard::Up, Link::Online),
        (Daemon::Terminals, Heard::Ended, Link::Reconnecting),
        (Daemon::Terminals, Heard::Failed, Link::Offline),
        (Daemon::Chats, Heard::Ended, Link::Offline),
        (Daemon::Terminals, Heard::Up, Link::Reconnecting),
        (Daemon::Chats, Heard::Up, Link::Online),
    ];
    for (daemon, word, then) in steps {
        assert!(hosts.heard(&id, daemon, word), "{daemon:?} {word:?} is news");
        assert_eq!(link(&hosts, &id), Some(then), "after {daemon:?} {word:?}");
    }
    assert!(!hosts.heard(&id, Daemon::Chats, Heard::Up), "said again, it's no news");
}

/// A worktree's row says nothing of this machine; a member's name, and how its link stands while
/// it isn't online; and only that it's offline for a host the pool doesn't list. Its glyph shows
/// this machine's system, a member's as the gateway lists it, and none for a host it doesn't.
#[test]
fn a_worktrees_row_names_its_host_and_how_its_link_stands() {
    let mut hosts = Hosts::new(Own::default());
    hosts.set_members(vec![member(1, "Studio")]);
    let id = HostId::Member(DeviceId::from_bytes([1; 32]));
    let on_row = |hosts: &Hosts, id| {
        let row = hosts.on_row(id);
        (row.name.as_ref().map(ToString::to_string), row.link)
    };
    let studio = Some("Studio".to_owned());
    assert_eq!(on_row(&hosts, &HostId::This), (None, None));
    let reconnecting = Some(Line::marked(Mark::Working, "Reconnecting"));
    assert_eq!(on_row(&hosts, &id), (studio.clone(), reconnecting), "beside a spinner, no \"…\"");
    hosts.heard(&id, Daemon::Terminals, Heard::Up);
    assert_eq!(on_row(&hosts, &id), (studio.clone(), None));
    hosts.heard(&id, Daemon::Terminals, Heard::Failed);
    assert_eq!(on_row(&hosts, &id), (studio, Some(Line::said("Offline"))));
    let unlisted = HostId::Member(DeviceId::from_bytes([9; 32]));
    assert_eq!(on_row(&hosts, &unlisted), (None, Some(Line::said("Offline"))));
    let system = |id| hosts.on_row(id).system;
    assert_eq!(system(&HostId::This), Some(System::THIS));
    assert_eq!(system(&id), Some(System::MacOs), "as Member::unreachable lists it");
    assert_eq!(system(&unlisted), None);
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
    hosts.heard(&studio, Daemon::Terminals, Heard::Up);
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
fn a_members_system_is_read_while_it_is_offline_and_this_machine_says_its_own() {
    let mut hosts = Hosts::new(Own::default());
    let id = HostId::Member(DeviceId::from_bytes([1; 32]));
    let server = Member {
        system: System::Linux,
        ..member(1, "server")
    };
    hosts.set_members(vec![server]);
    hosts.heard(&id, Daemon::Workspace, Heard::Failed);
    let host = hosts.get(&id).unwrap();
    assert_eq!((host.link(), host.system()), (Some(Link::Offline), System::Linux));
    assert_eq!(hosts.this().system(), System::THIS);
}

#[test]
fn this_machine_has_no_link_and_hears_nothing() {
    let mut hosts = Hosts::new(Own::default());
    assert_eq!(hosts.this().link(), None);
    assert!(!hosts.heard(&HostId::This, Daemon::Terminals, Heard::Failed));
    assert_eq!(hosts.this().link(), None);
    assert!(hosts.this().terminals().is_none(), "a test's machine runs no daemon");
    let stranger = HostId::Member(DeviceId::from_bytes([9; 32]));
    assert!(!hosts.heard(&stranger, Daemon::Terminals, Heard::Up), "no such member");
}

#[gpui_kit::test]
fn a_member_the_gateway_reaches_again_is_tried_at_once_and_its_waits_start_over(
    cx: &mut TestAppContext,
) {
    let id = HostId::Member(DeviceId::from_bytes([1; 32]));
    let listed = |connected: bool, cx: &mut TestAppContext| {
        let studio = Member {
            connected,
            ..member(1, "studio")
        };
        cx.update(|cx| set_members(cx, vec![studio]));
        cx.run_until_parked();
    };
    cx.update(|cx| init(cx, Own::default()));
    listed(false, cx);

    let tried = Rc::new(Cell::new(0));
    let mut retry = cx.update(|cx| Retry::of(&id, cx));
    let trying = cx.update(|cx| {
        let tried = tried.clone();
        cx.spawn(async move |cx| {
            loop {
                retry.wait(cx).await;
                tried.set(tried.get() + 1);
            }
        })
    });
    cx.run_until_parked();
    assert_eq!(tried.get(), 0, "away, it's waited for");
    cx.executor().advance_clock(REACHING.first());
    cx.run_until_parked();
    assert_eq!(tried.get(), 1);
    listed(false, cx);
    assert_eq!(tried.get(), 1, "listed again as it was, it's still waited for");

    listed(true, cx);
    assert_eq!(tried.get(), 2, "back, it's tried before the wait is over");
    cx.executor().advance_clock(REACHING.first());
    cx.run_until_parked();
    assert_eq!(tried.get(), 3, "and its waits start over");
    drop(trying);

    let mut retry = cx.update(|cx| Retry::of(&id, cx));
    listed(false, cx);
    listed(true, cx);
    let waited = Rc::new(Cell::new(false));
    let waiting = cx.update(|cx| {
        let waited = waited.clone();
        cx.spawn(async move |cx| {
            retry.wait(cx).await;
            waited.set(true);
        })
    });
    cx.run_until_parked();
    assert!(waited.get(), "back while an attempt was under way, it's tried again at once");
    drop(waiting);
}
