use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use gpui_kit::{Entity, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_term_control::{
    Actor, ActorKind, ClientError, Event, EventKind, Handle, NameFrom, Status, TerminalRecord,
    TerminalSummary,
};

use crate::hosts::{self, Hosts, Link, Member};
use crate::place::{HostId, Seat};
use crate::remote_access::enrolment;
use crate::shell::Shell;
use crate::terminals::watch::Listed;
use crate::test_support::{repo, shell_with, terminal_listed, terminal_record};
use crate::workspace_service::stand_in::{StandIn, keeping};

/// A member of the pool whose terminals can't be reached, registered, with a project of its own
/// at `root`, which its workspace service lists, listed with its checkouts: the member.
fn on_a_member(shell: &Entity<Shell>, root: &Path, cx: &mut TestAppContext) -> HostId {
    let key = DeviceId::from_bytes([3; 32]);
    let (_, workspace) = StandIn::serve(keeping(&[root]));
    let studio = Member {
        workspace,
        ..Member::unreachable(key, "studio")
    };
    cx.update(|cx| hosts::set_members(cx, vec![studio]));
    let host = HostId::Member(key);
    shell.update(cx, |shell, _| {
        let worktrees = koyo_git::Repo::open(&koyo_git::Place::Here, root)
            .unwrap()
            .worktrees()
            .unwrap();
        let seat = Seat {
            host,
            path: root.to_owned(),
        };
        shell.workspace.list_stand_in(seat, worktrees);
    });
    cx.run_until_parked();
    host
}

/// The terminal tabs of the checkout at `root` on `host`, by their titles.
fn tabs_on(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let mut titles: Vec<String> = (workspace.terminal_tabs())
            .filter(|(unit, _)| unit.is_at(&Seat { host, path: root.to_owned() }))
            .filter_map(|(_, id)| {
                let (at, _) = workspace.find_pane(|pane| pane.terminal() == Some(id))?;
                let unit = &workspace.projects[at.0].branches[at.1];
                Some(unit.tabs()[at.2].first().title.to_string())
            })
            .collect();
        titles.sort();
        titles
    })
}

fn link(host: HostId, cx: &TestAppContext) -> Option<Link> {
    cx.read(|cx| Hosts::global(cx).get(&host).and_then(hosts::Host::link))
}

fn restored(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &TestAppContext) -> bool {
    cx.read(|cx| shell.read(cx).terminals.restored(host, root))
}

/// The member's checkout is a folder of its own: the stand-in names a checkout by its folder
/// alone, and one id two hosts list is one worktree, on the host that listed it last.
#[gpui_kit::test]
fn one_terminal_handle_on_two_hosts_is_two_tabs(cx: &mut TestAppContext) {
    let root = repo("hosts-one-handle", &[("README.md", "hi\n")]);
    let theirs = repo("hosts-one-handle-theirs", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let member = on_a_member(&shell, &theirs, cx);
    shell.update(cx, |shell, cx| {
        let here = vec![terminal_listed("term_same", "zsh", &root)];
        shell.take_terminals(HostId::This, std::slice::from_ref(&root), here, cx);
        let there = vec![terminal_listed("term_same", "zsh", &theirs)];
        shell.take_terminals(member, std::slice::from_ref(&theirs), there, cx);
    });

    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["zsh"]);
    assert_eq!(tabs_on(&shell, member, &theirs, cx), ["zsh"]);
    shell.read_with(cx, |shell, _| {
        let handle = Handle("term_same".into());
        let here = shell.terminals.tab_of(HostId::This, &handle);
        let there = shell.terminals.tab_of(member, &handle);
        assert!(here.is_some() && there.is_some(), "a tab on each host");
        assert_ne!(here, there, "the same handle on two hosts is two terminals");
    });
}

#[gpui_kit::test]
fn a_list_that_fails_closes_no_pane_and_one_that_lands_later_restores_and_reconciles(
    cx: &mut TestAppContext,
) {
    let root = repo("hosts-failed-list", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let member = on_a_member(&shell, &root, cx);
    assert_eq!(link(member, cx), Some(Link::Offline), "its watch couldn't list it");
    shell.update(cx, |shell, _| {
        let at = Seat {
            host: member,
            path: root.clone(),
        };
        for (handle, name) in [("term_kept", "zsh"), ("term_gone", "build")] {
            let named = (name.into(), NameFrom::Made);
            let id = shell.terminals.bring_back(member, Handle(handle.into()), named);
            shell.workspace.add_terminal_tab(&at, id, name.into(), false);
        }
    });

    let refused = io::Error::new(io::ErrorKind::ConnectionRefused, "the host is away");
    let failed = Listed::Failed(ClientError::Offline(refused));
    let again = shell.update(cx, |shell, cx| shell.listed(member, failed, cx));
    assert!(again, "it's asked again");
    assert_eq!(tabs_on(&shell, member, &root, cx), ["build", "zsh"], "no pane closes");
    assert!(!restored(&shell, member, &root, cx), "nothing was restored");
    assert_eq!(link(member, cx), Some(Link::Offline));

    let landed = Listed::Terminals(vec![
        terminal_listed("term_kept", "zsh", &root),
        terminal_listed("term_new", "tests", &root),
    ]);
    let again = shell.update(cx, |shell, cx| shell.listed(member, landed, cx));
    assert!(!again);
    assert_eq!(
        tabs_on(&shell, member, &root, cx),
        ["tests", "zsh"],
        "the list keeps what runs, takes what doesn't, and adds what's new"
    );
    assert!(restored(&shell, member, &root, cx));
    assert_eq!(link(member, cx), Some(Link::Online));

    shell.update(cx, |shell, cx| shell.lost_terminals(member, cx));
    assert_eq!(link(member, cx), Some(Link::Reconnecting));
    assert_eq!(tabs_on(&shell, member, &root, cx), ["tests", "zsh"], "the panes stay");
    let back = Listed::Terminals(vec![terminal_listed("term_new", "tests", &root)]);
    shell.update(cx, |shell, cx| shell.listed(member, back, cx));
    assert_eq!(
        tabs_on(&shell, member, &root, cx),
        ["tests"],
        "a terminal that closed while the host was away takes its pane once it lists again"
    );
    assert_eq!(link(member, cx), Some(Link::Online));
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), Vec::<String>::new());
}

/// A terminal of no worktree gets no tab, though its folder is a checkout the window restores,
/// as an enrolment's is in a home that is a repository; the checkout's shell beside it does.
#[gpui_kit::test]
fn a_terminal_of_no_worktree_gets_no_tab_though_its_folder_is_a_checkout(cx: &mut TestAppContext) {
    let root = repo("restore-no-worktree", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let at = root.to_str().unwrap();
    let enrolling = TerminalSummary {
        record: TerminalRecord {
            worktree: None,
            name: "buildbox".into(),
            labels: BTreeSet::from([enrolment::LABEL.to_owned()]),
            ..terminal_record("term_enrolling", at, Status::Running, "ssh")
        },
        preview: String::new(),
    };
    let listed = vec![enrolling, terminal_listed("term_shell", "zsh", &root)];
    let fresh = std::slice::from_ref(&root);
    shell.update(cx, |shell, cx| shell.take_terminals(HostId::This, fresh, listed, cx));
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["zsh"]);
    shell.read_with(cx, |shell, _| {
        let enrolling = Handle("term_enrolling".into());
        assert_eq!(shell.terminals.tab_of(HostId::This, &enrolling), None);
    });
}

/// A terminal Koyo opens in a checkout, as a Cloud worktree's process, gets a tab of it while the
/// window is open, as one an agent opens does; one the person opened elsewhere doesn't.
#[gpui_kit::test]
fn a_terminal_koyo_opens_gets_a_tab_of_its_checkout(cx: &mut TestAppContext) {
    let root = repo("koyo-opens", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let at = root.to_str().unwrap();
    let opened = |handle: &str, created_by: Actor| Event {
        handle: Handle(handle.into()),
        kind: EventKind::Opened {
            terminal: Box::new(TerminalRecord {
                created_by,
                ..terminal_record(handle, at, Status::Running, "command running")
            }),
        },
    };
    let person = Actor {
        kind: ActorKind::Human,
        id: "human".into(),
        label: "you".into(),
    };
    for event in [opened("web", Actor::system()), opened("elsewhere", person)] {
        shell.update(cx, |shell, cx| shell.terminal_notice(HostId::This, &event, cx));
    }
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["web"]);
}
