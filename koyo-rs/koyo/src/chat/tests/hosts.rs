//! The chats of two hosts (`docs/remote.md` 6.1): the same thread id on each is two chats, each in
//! a tab on its own host's checkout; a host that can't be reached keeps its chats' panes, and a
//! member's chat says only that it can't reach it (10.3), where this machine's says why.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use koyo_agent::client::ClientError;
use koyo_agent::ids::ThreadId;
use koyo_agent::session::Session;
use koyo_gateway_control::DeviceId;
use serde_json::json;

use super::drawing::shell_with_chat;
use super::stand_in::{Call, Reply, StandIn, until};
use super::{snapshot, summary};
use crate::hosts::over_pipes;
use crate::chat::view::ChatView;
use crate::chat::{Chats, Connection};
use crate::hosts;
use crate::place::{HostId, Seat};
use crate::shell::{Shared, Shell};
use crate::test_support::{draw, repo, shell_with};

/// A host that has the chat `0001`, called `title`, in the checkout at `cwd`, with its tab open.
fn having(cwd: &Path, title: &'static str) -> impl Fn(&Call) -> Reply + Send + Sync + 'static {
    let cwd = cwd.to_owned();
    move |call| match call.method {
        "FollowThreads" => Reply::of(json!([summary("0001", &cwd, title, true)])),
        _ => Reply::of(json!({})),
    }
}

/// `member` registered, with a project of its own at `root` listed with its checkouts.
fn on_a_member(
    shell: &Entity<Shell>,
    member: hosts::Member,
    root: &Path,
    cx: &mut TestAppContext,
) -> HostId {
    let key = member.key;
    cx.update(|cx| hosts::set_members(cx, vec![member]));
    let member = HostId::Member(key);
    shell.update(cx, |shell, cx| {
        let worktrees = koyo_git::Repo::open(&koyo_git::Place::Here, root)
            .unwrap()
            .worktrees()
            .unwrap();
        let seat = Seat {
            host: member,
            path: root.to_owned(),
        };
        (shell.shared).update(cx, |shared, _| shared.workspace.list_stand_in(seat, worktrees));
    });
    cx.run_until_parked();
    member
}

fn chats_on(shell: &Entity<Shell>, host: HostId, cx: &TestAppContext) -> Entity<Chats> {
    shell.read_with(cx, |shell, cx| shell.shared.read(cx).chat_tabs.of(&host).unwrap().clone())
}

/// The titles of the chat panes on `host`'s checkout at `root`.
fn titles_on(shell: &Entity<Shell>, host: HostId, root: &Path, cx: &TestAppContext) -> Vec<String> {
    shell.read_with(cx, |shell, cx| {
        let at = Seat {
            host,
            path: root.to_owned(),
        };
        let workspace = &shell.shared.read(cx).workspace;
        let (project, branch) = workspace.unit_at(&at).unwrap();
        let unit = &workspace.projects[project].branches[branch];
        (unit.tabs().iter())
            .flat_map(|tab| tab.chat_panes().map(|(pane, _)| pane).collect::<Vec<_>>())
            .filter_map(|pane| {
                let (at, _) = workspace.find_pane(|found| found.id == pane)?;
                let unit = &workspace.projects[at.0].branches[at.1];
                Some(unit.tabs()[at.2].first().title.to_string())
            })
            .collect()
    })
}

#[gpui_kit::test]
fn the_same_thread_on_two_hosts_is_two_chats_each_in_a_tab_on_its_host(cx: &mut TestAppContext) {
    let root = repo("chat-two-hosts", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    let here = StandIn::start("chat-two-hosts-here", having(&root, "Here"));
    let there = StandIn::start("chat-two-hosts-there", having(&root, "There"));
    let mine = chats_on(&shell, HostId::This, cx);
    mine.update(cx, |chats, cx| {
        chats.use_over(here.connecting(), cx);
        chats.connect(cx);
    });
    let studio = there.member(DeviceId::from_bytes([5; 32]), "studio");
    let member = on_a_member(&shell, studio, &root, cx);
    let theirs = chats_on(&shell, member, cx);
    theirs.update(cx, Chats::connect);
    let id = ThreadId("0001".into());
    until(cx, "both hosts list their chat", |cx| {
        let listed = |chats: &Entity<Chats>, cx: &TestAppContext| {
            chats.read_with(cx, |chats, _| chats.summary(&id).is_some())
        };
        listed(&mine, cx) && listed(&theirs, cx)
    });
    draw(window, cx);

    assert_eq!(titles_on(&shell, HostId::This, &root, cx), ["Here"]);
    assert_eq!(titles_on(&shell, member, &root, cx), ["There"]);
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let (here, there) = (
            workspace.find_chat_pane(HostId::This, &id),
            workspace.find_chat_pane(member, &id),
        );
        assert!(here.is_some() && there.is_some());
        assert_ne!(here, there, "one thread id, two chats");
    });
}

#[gpui_kit::test]
fn a_host_that_cant_be_reached_keeps_its_chats_panes(cx: &mut TestAppContext) {
    let root = repo("chat-host-away", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    let key = DeviceId::from_bytes([6; 32]);
    cx.update(|cx| hosts::set_members(cx, vec![hosts::Member::unreachable(key, "away")]));
    let member = HostId::Member(key);
    let id = ThreadId("0001".into());
    let pane = shell.update(cx, |shell, cx| {
        let worktrees = koyo_git::Repo::open(&koyo_git::Place::Here, &root)
            .unwrap()
            .worktrees()
            .unwrap();
        let seat = Seat {
            host: member,
            path: root.clone(),
        };
        shell.shared.update(cx, |shared, _| {
            shared.workspace.list_stand_in(seat, worktrees);
            shared.chat_tabs.bring_back(member, &id);
            let at = Seat {
                host: member,
                path: root.clone(),
            };
            shared.workspace.add_chat_tab(&at, id.clone(), "claude", false)
        })
    });
    let theirs = chats_on(&shell, member, cx);
    theirs.update(cx, Chats::connect);
    until(cx, "an attempt to reach it fails", |cx| {
        let connection = theirs.read_with(cx, |chats, _| chats.connection().clone());
        matches!(connection, Connection::Failed(_))
    });
    draw(window, cx);
    shell.update(cx, |shell, cx| shell.shared.update(cx, Shared::follow_chats));
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        assert_eq!(workspace.find_chat_pane(member, &id).map(|(_, pane)| pane), pane);
    });
    assert_eq!(
        cx.read(|cx| hosts::Hosts::global(cx).get(&member).and_then(hosts::Host::link)),
        Some(hosts::Link::Offline)
    );
}

/// A member's network as a test has it: the connections to its agent host open now, which end
/// once it's down, as no new one is made then.
#[derive(Default)]
struct Network {
    down: bool,
    open: Vec<UnixStream>,
}

/// The connection refused while a network's down, or this machine's host isn't there.
fn refused() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionRefused, "nobody listens")
}

/// The member `key`, called `name`, whose agent host `host` plays while `network` is up.
fn behind(host: &StandIn, key: DeviceId, name: &str, network: &Arc<Mutex<Network>>) -> hosts::Member {
    let (socket, network) = (host.dir.socket(), Arc::clone(network));
    hosts::Member {
        chats: over_pipes(move || {
            let mut network = network.lock().unwrap();
            if network.down {
                return Err(refused());
            }
            let stream = koyo_daemon::connect(&socket)?;
            network.open.push(stream.try_clone()?);
            Ok(stream)
        }),
        ..host.member(key, name)
    }
}

/// Takes `network` down: what's open on it ends, and nothing is made on it again.
fn take_down(network: &Mutex<Network>) {
    let mut network = network.lock().unwrap();
    network.down = true;
    for stream in network.open.drain(..) {
        stream.shutdown(Shutdown::Both).unwrap();
    }
}

/// The view of `host`'s chat `id`, its tab shown.
fn shown(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    (host, id): (HostId, &ThreadId),
    cx: &mut TestAppContext,
) -> Entity<ChatView> {
    let pane = shell.update(cx, |shell, cx| {
        let found = shell.shared.read(cx).workspace.find_chat_pane(host, id);
        let ((project, branch, tab), pane) = found.unwrap();
        shell.pick_tab(project, branch, tab, cx);
        pane
    });
    draw(window, cx);
    shell.read_with(cx, |shell, cx| shell.shared.read(cx).chat_tabs.view(pane).unwrap().clone())
}

/// Sends `text` from `view`'s composer as Enter does: why it didn't go, as the composer says it.
fn not_sent(window: AnyWindowHandle, view: &Entity<ChatView>, text: &str, cx: &mut TestAppContext) -> String {
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    (cx.update_window(window, |_, window, cx| {
        composer.update(cx, |composer, cx| {
            (composer.text).update(cx, |typed, cx| typed.set_value(text.to_owned(), window, cx));
            composer.send(window, cx);
        });
    }))
    .unwrap();
    until(cx, "the send to fail", |cx| {
        composer.read_with(cx, |composer, _| composer.error.is_some())
    });
    composer.read_with(cx, |composer, _| composer.error.clone().unwrap().to_string())
}

/// Waits until `chats` can't reach their host: what they say of it.
fn unreached(chats: &Entity<Chats>, cx: &mut TestAppContext) -> Connection {
    until(cx, "an attempt to reach the host fails", |cx| {
        chats.read_with(cx, |chats, _| matches!(chats.connection(), Connection::Failed(_)))
    });
    chats.read_with(cx, |chats, _| chats.connection().clone())
}

/// What `chats` say of a connection to their host that closed.
fn closed(chats: &Entity<Chats>, cx: &TestAppContext) -> String {
    chats.read_with(cx, |chats, cx| chats.why(&ClientError::Closed, cx).to_string())
}

#[gpui_kit::test]
fn a_members_chat_whose_connection_ends_says_only_that_it_cant_reach_it(cx: &mut TestAppContext) {
    let root = repo("chat-member-gone", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    let cwd = root.clone();
    let host = StandIn::start("chat-member-gone-host", move |call| match call.method {
        "FollowThreads" => Reply::of(json!([summary("0001", &cwd, "There", true)])),
        "OpenThread" => Reply::of(serde_json::to_value(snapshot("0001", 1, Vec::new())).unwrap()),
        _ => Reply::of(json!({})),
    });
    let network = Arc::new(Mutex::new(Network::default()));
    let studio = behind(&host, DeviceId::from_bytes([7; 32]), "studio", &network);
    let member = on_a_member(&shell, studio, &root, cx);
    let theirs = chats_on(&shell, member, cx);
    theirs.update(cx, Chats::connect);
    until(cx, "the member's host reached", |cx| {
        theirs.read_with(cx, |chats, _| *chats.connection() == Connection::Connected)
    });
    let view = shown(window, &shell, (member, &ThreadId("0001".into())), cx);

    take_down(&network);
    assert_eq!(unreached(&theirs, cx), Connection::Failed("Can't reach studio.".into()));
    assert_eq!(not_sent(window, &view, "still there?", cx), "Can't reach studio.");
    assert_eq!(closed(&theirs, cx), "Can't reach studio.");
}

#[gpui_kit::test]
fn this_machines_chat_that_cant_reach_its_host_says_why_in_its_own_words(cx: &mut TestAppContext) {
    let (window, shell, view, _) = shell_with_chat("chat-own-gone", snapshot("0001", 1, Vec::new()), cx);
    let mine = chats_on(&shell, HostId::This, cx);
    mine.update(cx, |chats, cx| {
        chats.use_over(
            Session::new(|| Err(ClientError::Io(refused()))).unwrap(),
            cx,
        );
        chats.connect(cx);
    });

    assert_eq!(unreached(&mine, cx), Connection::Failed("nobody listens".into()));
    assert_eq!(not_sent(window, &view, "still there?", cx), "nobody listens");
    assert_eq!(closed(&mine, cx), "the agent host closed the connection");
}
