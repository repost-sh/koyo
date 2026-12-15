//! **Move to** (`docs/cloud.md` 6.4): this Mac when the work is elsewhere, then Cloud, the
//! person's Linux servers but the one the work is on, each dimmed with why it can't take the
//! work, and never a Mac (C2); Cloud dimmed with where to add a server while there's none, and
//! left out with none but the work's.

use gpui_kit::TestAppContext;
use koyo_gateway_control::{DeviceId, System};
use koyo_workspace_control::{Check, Facts, Readiness, Step, Unready};

use super::{Entry, Item, destinations};
use crate::hosts::{self, Daemon, Heard, Member, Pool};
use crate::place::HostId;
use crate::test_support::init;
use crate::workspace_service::stand_in::cloud;
use crate::workspace_service::{told_cloud, told_facts};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);
const MINI: DeviceId = DeviceId::from_bytes([3; 32]);

fn key(byte: u8) -> DeviceId {
    DeviceId::from_bytes([byte; 32])
}

/// The member `key` called `name`, a Linux server none of whose services is reached.
fn server(key: DeviceId, name: &str) -> Member {
    Member {
        system: System::Linux,
        ..Member::unreachable(key, name)
    }
}

/// mini, a Mac host.
fn mac() -> Member {
    Member {
        system: System::MacOs,
        ..Member::unreachable(MINI, "mini")
    }
}

/// The pool: this Mac, and `members`, Cloud on each as the window heard it, or not yet.
fn pool(members: Vec<(Member, Option<Readiness>)>, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let heard: Vec<(HostId, Readiness)> = (members.iter())
            .filter_map(|(member, heard)| Some((HostId::Member(member.key), heard.clone()?)))
            .collect();
        let members = members.into_iter().map(|(member, _)| member).collect();
        hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members }));
        for (host, readiness) in heard {
            told_cloud(host, cloud(readiness), cx);
        }
    });
}

/// What **Move to** lists for a worktree on `from`.
fn listed(from: HostId, cx: &TestAppContext) -> Vec<Item> {
    cx.read(|cx| destinations(&from, cx))
}

/// An entry that moves the work to `host`.
fn to(label: &str, host: HostId) -> Entry {
    Entry {
        label: label.to_owned(),
        to: Some(host),
    }
}

/// An entry dimmed.
fn dimmed(label: &str) -> Entry {
    Entry {
        label: label.to_owned(),
        to: None,
    }
}

/// What a Linux host that has git says of itself.
fn facts() -> Facts {
    Facts {
        home: "/home/me".into(),
        shell: "/bin/zsh".into(),
        data_dir: "/data".into(),
        worktrees_dir: "/work".into(),
        worktrees_dir_chosen: false,
        waits_for_login: false,
        git: Some("2.47.3".into()),
        system: System::Linux,
        cloud: cloud(Readiness::Ready),
    }
}

#[gpui_kit::test]
fn move_to_offers_this_mac_when_the_work_is_elsewhere_then_cloud_s_servers_dimmed_with_why(
    cx: &mut TestAppContext,
) {
    cx.update(init);
    let (attic, forge, lab) = (key(4), key(5), key(6));
    let (vault, pier) = (key(8), key(9));
    let cut_off = Unready::NoNetwork {
        bridge: "koyobr0".into(),
        failed: Check::Name,
    };
    let preparing = Readiness::Preparing {
        done: Vec::new(),
        step: None,
    };
    let cut_off = Readiness::NotReady {
        reason: cut_off,
        done: Vec::new(),
        failed: Some(Step::Network),
    };
    pool(
        vec![
            (server(BUILDBOX, "buildbox"), Some(Readiness::Ready)),
            (server(attic, "attic"), Some(Readiness::Ready)),
            (server(forge, "forge"), Some(preparing)),
            (server(lab, "lab"), Some(Readiness::Ready)),
            (server(vault, "vault"), Some(cut_off)),
            (server(pier, "pier"), None),
            (mac(), Some(Readiness::Ready)),
        ],
        cx,
    );
    cx.update(|cx| {
        hosts::heard(cx, &HostId::Member(lab), Daemon::Workspace, Heard::Failed);
        told_facts(HostId::Member(attic), Facts { git: None, ..facts() }, cx);
    });
    let dimmed_each = |but_buildbox: bool| {
        let buildbox = (!but_buildbox).then(|| to("buildbox", HostId::Member(BUILDBOX)));
        let mut each = vec![dimmed("attic · git isn't installed on attic.")];
        each.extend(buildbox);
        each.extend([
            dimmed("forge · Preparing for Cloud"),
            dimmed("lab · Offline"),
            dimmed("pier · Reconnecting"),
            dimmed("vault · Not ready for Cloud: its containers get no network."),
        ]);
        each
    };
    assert_eq!(
        listed(HostId::This, cx),
        [Item::Cloud(dimmed_each(false))],
        "no This Mac for work on it, every server by name, never the Mac"
    );
    assert_eq!(
        listed(HostId::Member(BUILDBOX), cx),
        [Item::Entry(to("This Mac", HostId::This)), Item::Cloud(dimmed_each(true))],
        "This Mac first, then the servers but the one the work is on"
    );
}

#[gpui_kit::test]
fn cloud_is_dimmed_with_no_server_and_left_out_with_none_but_the_work_s(
    cx: &mut TestAppContext,
) {
    cx.update(init);
    pool(vec![(mac(), Some(Readiness::Ready))], cx);
    let added = "Cloud · Add a Linux server in Settings → Remote Access.";
    let no_server = || Item::Entry(dimmed(added));
    assert_eq!(listed(HostId::This, cx), [no_server()]);
    assert_eq!(
        listed(HostId::Member(MINI), cx),
        [Item::Entry(to("This Mac", HostId::This)), no_server()],
        "a Mac's work goes to this Mac"
    );

    pool(vec![(server(BUILDBOX, "buildbox"), Some(Readiness::Ready))], cx);
    let buildbox = to("buildbox", HostId::Member(BUILDBOX));
    assert_eq!(listed(HostId::This, cx), [Item::Cloud(vec![buildbox])]);
    assert_eq!(
        listed(HostId::Member(BUILDBOX), cx),
        [Item::Entry(to("This Mac", HostId::This))],
        "no Cloud with none but the work's server"
    );
}
