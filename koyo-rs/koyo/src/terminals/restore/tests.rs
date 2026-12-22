use std::io;
use std::path::Path;

use gpui_kit::{Entity, TestAppContext};
use koyo_gateway_control::DeviceId;
use koyo_term_control::{
    Actor, ActorKind, ClientError, Event, EventKind, Exit, Handle, Status, TerminalRecord,
    TerminalSummary,
};

use crate::hosts::over_pipes;
use crate::hosts::{self, Hosts, Link, Member};
use crate::model::{Grouped, TermRef, TerminalGroup};
use crate::place::{HostId, Seat};
use crate::shell::{Shared, Shell};
use crate::terminals::watch::Listed;
use crate::test_support::{repo, shell_with, terminal_listed, terminal_record};
use crate::workspace_service::stand_in::{StandIn, keeping};

/// A member of the pool whose terminals can't be reached, registered, with a project of its own
/// at `root`, which its workspace service lists, listed with its checkouts: the member.
fn on_a_member(shell: &Entity<Shell>, root: &Path, cx: &mut TestAppContext) -> HostId {
    let key = DeviceId::from_bytes([3; 32]);
    let (_, workspace) = StandIn::serve(keeping(&[root]));
    let studio = Member {
        workspace: over_pipes(workspace),
        ..Member::unreachable(key, "studio")
    };
    cx.update(|cx| hosts::set_members(cx, vec![studio]));
    let host = HostId::Member(key);
    shared(shell, cx).update(cx, |shared, _| {
        let worktrees = koyo_git::Repo::open(&koyo_git::Place::Here, root)
            .unwrap()
            .worktrees()
            .unwrap();
        let seat = Seat {
            host,
            path: root.to_owned(),
        };
        shared.workspace.list_stand_in(seat, worktrees);
    });
    cx.run_until_parked();
    host
}

/// What the window's shell shares with the app's other windows.
fn shared(shell: &Entity<Shell>, cx: &TestAppContext) -> Entity<Shared> {
    shell.read_with(cx, |shell, _| shell.shared.clone())
}

/// The terminals of the checkout at `root` on `host`, by their names as their group lists them,
/// or their panes' titles for those of their own.
fn tabs_on(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &TestAppContext) -> Vec<String> {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let mut titles: Vec<String> = (workspace.terminals_held())
            .filter(|(unit, _)| unit.is_at(&Seat { host, path: root.to_owned() }))
            .filter_map(|(unit, held)| {
                let pane = unit
                    .tabs()
                    .iter()
                    .flat_map(|tab| tab.panes())
                    .find(|pane| pane.holds_terminal(held))?;
                let grouped = (pane.terminal_group().into_iter())
                    .flat_map(TerminalGroup::terminals)
                    .find(|grouped| grouped.terminal == *held);
                Some(
                    grouped
                        .map_or(&pane.title, |grouped| &grouped.title)
                        .to_string(),
                )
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
    cx.read(|cx| shell.read(cx).shared.read(cx).terminals.restored(host, root))
}

/// The member's checkout is a folder of its own: the stand-in names a checkout by its folder
/// alone, and one id two hosts list is one worktree, on the host that listed it last.
#[gpui_kit::test]
fn one_terminal_handle_on_two_hosts_is_two_tabs(cx: &mut TestAppContext) {
    let root = repo("hosts-one-handle", &[("README.md", "hi\n")]);
    let theirs = repo("hosts-one-handle-theirs", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let member = on_a_member(&shell, &theirs, cx);
    shared(&shell, cx).update(cx, |shared, cx| {
        let here = vec![terminal_listed("term_same", "zsh", &root)];
        shared.take_terminals(HostId::This, std::slice::from_ref(&root), here, cx);
        let there = vec![terminal_listed("term_same", "zsh", &theirs)];
        shared.take_terminals(member, std::slice::from_ref(&theirs), there, cx);
    });

    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["zsh"]);
    assert_eq!(tabs_on(&shell, member, &theirs, cx), ["zsh"]);
    shared(&shell, cx).read_with(cx, |shared, _| {
        let handle = Handle("term_same".into());
        let here = shared.terminal_tab(HostId::This, &handle);
        let there = shared.terminal_tab(member, &handle);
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
    let shared = shared(&shell, cx);
    shared.update(cx, |shared, _| {
        let at = Seat {
            host: member,
            path: root.clone(),
        };
        for (handle, name) in [("term_kept", "zsh"), ("term_gone", "build")] {
            let terminal = shared.terminals.bring_back(member, Handle(handle.into()));
            let grouped = Grouped {
                terminal,
                title: name.into(),
            };
            shared.workspace.add_terminal(&at, grouped, false);
        }
    });

    let refused = io::Error::new(io::ErrorKind::ConnectionRefused, "the host is away");
    let failed = Listed::Failed(ClientError::Offline(refused));
    let again = shared.update(cx, |shared, cx| shared.listed(member, failed, cx));
    assert!(again, "it's asked again");
    assert_eq!(tabs_on(&shell, member, &root, cx), ["build", "zsh"], "no pane closes");
    assert!(!restored(&shell, member, &root, cx), "nothing was restored");
    assert_eq!(link(member, cx), Some(Link::Offline));

    let landed = Listed::Terminals(vec![
        terminal_listed("term_kept", "zsh", &root),
        terminal_listed("term_new", "tests", &root),
    ]);
    let again = shared.update(cx, |shared, cx| shared.listed(member, landed, cx));
    assert!(!again);
    assert_eq!(
        tabs_on(&shell, member, &root, cx),
        ["tests", "zsh"],
        "the list keeps what runs, takes what doesn't, and adds what's new"
    );
    assert!(restored(&shell, member, &root, cx));
    assert_eq!(link(member, cx), Some(Link::Online));

    shared.update(cx, |shared, cx| shared.lost_terminals(member, cx));
    assert_eq!(link(member, cx), Some(Link::Reconnecting));
    assert_eq!(tabs_on(&shell, member, &root, cx), ["tests", "zsh"], "the panes stay");
    let back = Listed::Terminals(vec![terminal_listed("term_new", "tests", &root)]);
    shared.update(cx, |shared, cx| shared.listed(member, back, cx));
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
            ..terminal_record("term_enrolling", at, Status::Running, "ssh")
        },
        preview: String::new(),
    };
    let listed = vec![enrolling, terminal_listed("term_shell", "zsh", &root)];
    let fresh = std::slice::from_ref(&root);
    let shared = shared(&shell, cx);
    shared.update(cx, |shared, cx| shared.take_terminals(HostId::This, fresh, listed, cx));
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["zsh"]);
    shared.read_with(cx, |shared, _| {
        let enrolling = Handle("term_enrolling".into());
        assert_eq!(shared.terminal_tab(HostId::This, &enrolling), None);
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
        version: crate::test_support::next_version(),
        kind: EventKind::Opened {
            terminal: Box::new(TerminalRecord {
                created_by,
                ..terminal_record(handle, at, Status::Running, "")
            }),
        },
    };
    let person = Actor {
        kind: ActorKind::Human,
        id: "human".into(),
        label: "you".into(),
    };
    let phone = Actor {
        kind: ActorKind::Human,
        id: "mobile:1".into(),
        label: "iPhone".into(),
    };
    for event in [
        opened("web", Actor::system()),
        opened("elsewhere", person),
        opened("from-phone", phone),
    ] {
        shared(&shell, cx).update(cx, |shared, cx| {
            shared.terminal_notice(HostId::This, &event, cx);
        });
    }
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["from-phone", "web"]);
}

/// The tabs of the checkout at `root` on this machine by their titles, in their order, and the
/// place of the one shown.
fn row(shell: &Entity<Shell>, root: &Path, cx: &TestAppContext) -> (Vec<String>, Option<String>) {
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let at = workspace.unit_at(&Seat::here(root));
        let (project, branch) = at.expect("the checkout is listed");
        let unit = &workspace.projects[project].branches[branch];
        let group = unit
            .terminal_group()
            .and_then(|(_, pane)| pane.terminal_group());
        let titles = (group.into_iter().flat_map(TerminalGroup::terminals))
            .map(|grouped| grouped.title.to_string());
        (titles.collect(), group.map(|group| group.shown().title.to_string()))
    })
}

/// A terminal that ended with its daemon is the same terminal once it's run again under its
/// name, by the same handle, as Koyo runs a Cloud worktree's process again once the daemon is
/// back: it keeps its place in its group and whether it's shown through the restart, and follows
/// it.
#[gpui_kit::test]
fn a_terminal_a_daemon_restart_ended_keeps_its_tab_where_it_was_and_run_again(
    cx: &mut TestAppContext,
) {
    let root = repo("restart-keeps-tab", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let at = root.to_str().unwrap();
    let web = |incarnation, exit: Option<Exit>| TerminalSummary {
        record: TerminalRecord {
            runs: "web".into(),
            command: vec!["npm".into(), "run".into(), "dev".into()],
            incarnation,
            exit,
            ..terminal_record("term_web", at, Status::Running, "npm run dev")
        },
        preview: String::new(),
    };
    let zsh = terminal_listed("term_zsh", "zsh", &root);
    let shared = shared(&shell, cx);
    let tabs = shared.update(cx, |shared, cx| {
        let seat = Seat::here(&root);
        let tabs: Vec<TermRef> = [("term_web", "web", true), ("term_zsh", "zsh", false)]
            .into_iter()
            .map(|(handle, name, shown)| {
                let terminal = (shared.terminals).bring_back(HostId::This, Handle(handle.into()));
                let grouped = Grouped {
                    terminal: terminal.clone(),
                    title: name.into(),
                };
                shared.workspace.add_terminal(&seat, grouped, shown);
                terminal
            })
            .collect();
        let running = Listed::Terminals(vec![web(1, None), zsh.clone()]);
        shared.listed(HostId::This, running, cx);
        tabs
    });
    let before = row(&shell, &root, cx);
    assert_eq!(before, (vec!["web".to_owned(), "zsh".to_owned()], Some("web".to_owned())));

    let restarted = Exit {
        code: None,
        signal: None,
        daemon_restart: true,
        ended_ms: None,
    };
    shared.update(cx, |shared, cx| {
        shared.lost_terminals(HostId::This, cx);
        let back = Listed::Terminals(vec![web(1, Some(restarted)), zsh]);
        shared.listed(HostId::This, back, cx);
    });
    assert_eq!(row(&shell, &root, cx), before, "it stays where it was, shown");

    let version = crate::test_support::next_version();
    let again = Event {
        handle: Handle("term_web".into()),
        version,
        kind: EventKind::Opened {
            terminal: Box::new(TerminalRecord {
                version,
                ..web(2, None).record
            }),
        },
    };
    shared.update(cx, |shared, cx| shared.terminal_notice(HostId::This, &again, cx));
    assert_eq!(row(&shell, &root, cx), before, "run again, it has the place it had");
    let showing = shared.read_with(cx, |shared, _| {
        shared.workspace.find_pane(|pane| pane.holds_terminal(&tabs[0])).is_some()
    });
    assert!(showing, "the same terminal, by the same handle");
}

/// A tab that runs the person's shell a daemon restart ended again, not drawn yet, shows that
/// terminal: closed in its daemon before it ran again, the tab goes with it, as one showing it
/// does.
#[gpui_kit::test]
fn a_shell_to_run_again_goes_with_its_tab_once_its_daemon_closes_it(cx: &mut TestAppContext) {
    let root = repo("restore-respawn-closed", &[("README.md", "hi\n")]);
    let (_, shell) = shell_with(&[&root], cx);
    let mut ended = terminal_listed("term_shell", "zsh", &root);
    ended.record.created_by = Actor {
        kind: ActorKind::Human,
        id: "app".into(),
        label: "you".into(),
    };
    ended.record.exit = Some(Exit {
        code: None,
        signal: None,
        daemon_restart: true,
        ended_ms: None,
    });
    let fresh = std::slice::from_ref(&root);
    let shared = shared(&shell, cx);
    shared.update(cx, |shared, cx| {
        shared.take_terminals(HostId::This, fresh, vec![ended], cx);
    });
    assert_eq!(tabs_on(&shell, HostId::This, &root, cx), ["zsh"], "to run again");
    let closed = Event {
        handle: Handle("term_shell".into()),
        version: crate::test_support::next_version(),
        kind: EventKind::Closed,
    };
    shared.update(cx, |shared, cx| {
        shared.terminal_notice(HostId::This, &closed, cx);
    });
    cx.run_until_parked();
    assert!(tabs_on(&shell, HostId::This, &root, cx).is_empty(), "gone with it");
}
