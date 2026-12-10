//! Two hosts on one Mac (`docs/remote.md` 13): two data folders, each with its terminal daemon,
//! its agent host, its workspace service on the fake provider and a gateway on loopback, each on a
//! port of its own as its settings say, the second joined to the first's pool by a code the
//! first's local client mints (`loopback`). The app follows the first's gateway, the data folder
//! it runs on, and holds the second as a host the gateway reaches. Each holds a clone of one
//! repository, its `origin` the same remote in its two forms: this Mac's added through its own
//! workspace service, the second's added there as a person at it adds one, through its own
//! (`adding`), as nothing in this window adds a project on another host (`docs/hosts.md` H1); and
//! the window shows them as one project holding both hosts' checkouts (3.1), in one list with no
//! host's heading, the second's rows with its name after their branches (6.1, `rows`). A second
//! project only the second host holds, added the same way. A terminal opened in each host's
//! checkout, and a chat on the second's; then the second's gateway stopped: its panes stay with
//! the frame they last drew, its link goes Reconnecting, then Offline, and its worktrees' rows say
//! so, both its projects staying; started again, the terminal attaches again and goes on where it
//! was, and the chat answers. Last, the app quits and opens again on the same folders, and the
//! window is as it was, from what it kept and then with each host heard (`kept`). Then a
//! worktree moves to the second host and back, a move waits and is cancelled, one is refused, New
//! Worktree has no server for Cloud, and one is deleted with its parked copy (`moves`). Pictures in
//! `.artifacts/qa/hosts/`. The window is off screen, which the check counts as seen
//! (`sight::count_unseen`).
//!
//! ```sh
//! script/agent-host && Q=$PWD/.artifacts/h && rm -rf $Q && mkdir -p $Q/home $Q/tmp &&
//!   touch $Q/home/.zshrc && SHELL=/bin/zsh HOME=$Q/home TMPDIR=$Q/tmp KOYO_AGENT_PROVIDER=fake \
//!   KOYO_DATA_DIR=$Q/one KOYO_CONFIG_DIR=$Q/config \
//!   script/cargo run -p koyo --features visual-check -- --visual-check-hosts
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use koyo_agent::protocol::ids::ThreadId;
use koyo_gateway_control::{Client, DeviceId};
use koyo_term_control::{Handle, Status};

use super::control::holds;
use super::drive::{act, focused, type_line, wait, wait_until};
use super::{own_daemon, repository_at, scratch_repository};
use crate::hosts::{Host, Hosts, Link};
use crate::place::{HostId, Seat};
use crate::shell::NewTerminal;
use crate::test_support::try_git;
use crate::visual::{Drawn, Result, checkout, prompt, stop_host};
use adding::held_there;
use loopback::{
    Folder, emptied, join, start_daemons, start_gateway, stop_daemons, stop_gateway, stop_workspace,
};
use rows::rows_until;

mod adding;
mod kept;
pub mod lane_hosts;
pub(crate) mod loopback;
mod moves;
mod rows;

/// Where the pictures go, relative to the checkout.
const OUT: &str = ".artifacts/qa/hosts";
/// What the first gateway and the second are called in the pool.
const NAMES: (&str, &str) = ("First Mac", "Second Mac");
/// Longer than a tab takes to come into focus (`Settings::focus_fade`).
const FADE: Duration = Duration::from_secs(1);
/// How long the hosts get to answer through their gateways.
const PATIENCE: Duration = Duration::from_secs(60);
/// The remote both hosts' clones of one repository have as their `origin`, in its two forms: this
/// Mac's, and the second's.
const ORIGIN: (&str, &str) = (
    "https://github.com/koyo-check/hosts.git",
    "git@github.com:koyo-check/hosts.git",
);

pub fn run() -> ExitCode {
    crate::visual::run(draw)
}

/// The visual checks of the hosts, if one is asked for: two on one Mac (`--visual-check-hosts`),
/// the window on a lane (`--visual-check-lane`, `visual::lane`), and the loopback hosts that
/// prove it (`--visual-check-lane-hosts`).
pub fn check() -> Option<ExitCode> {
    let asked = |mode: &str| std::env::args().any(|arg| arg == mode);
    if asked("--visual-check-hosts") {
        return Some(run());
    }
    if asked("--visual-check-lane-hosts") {
        return Some(lane_hosts::run());
    }
    if asked("--visual-check-lane") {
        let areas: [crate::visual::lane::Steps; 3] = [
            crate::settings_view::remote_access::lane::steps,
            super::lane::steps,
            crate::chat::visual::lane::steps,
        ];
        return Some(crate::visual::lane::run(&areas));
    }
    None
}

fn draw() -> Result<Vec<String>> {
    crate::sight::count_unseen(true);
    if std::env::var_os("KOYO_AGENT_PROVIDER").is_none_or(|provider| provider != "fake") {
        return Err("set KOYO_AGENT_PROVIDER=fake, so the chats don't go to Claude".into());
    }
    let term = own_daemon()?;
    let one = Folder::at(&term_data(&term)?, NAMES.0, None)?;
    let mut said = Vec::new();
    kept::afresh(&one.data, &mut said)?;
    let two = Folder::at(&emptied(&one.data.join("second-host"))?, NAMES.1, None)?;
    let here = scratch_repository(OUT, "This Mac's scratch repository.\n")?;
    try_git(&here, &["remote", "add", "origin", ORIGIN.0])?;
    let out = checkout()?.join(OUT);
    let there = repository_at(&out.join("on-second"), "The second's.\n")?;
    try_git(&there, &["remote", "add", "origin", ORIGIN.1])?;
    let again = repository_at(&out.join("on-second-again"), "The second's other.\n")?;
    let mut drawn = Drawn::launched(OUT)?;
    let found = start_daemons(&two.data).and_then(|()| {
        let found = (|| {
            start_gateway(&one)?;
            start_gateway(&two)?;
            join(&one, &two, &mut said)?;
            let second = two_hosts(&mut drawn, (&here, &there, &again), &two, &mut said)?;
            kept::as_it_was(&mut drawn, second, &mut said)?;
            moves::moves(&mut drawn, (&here, second), &mut said)
        })();
        for folder in [&two, &one] {
            if let Err(error) = stop_gateway(folder) {
                said.push(error);
            }
        }
        stop_daemons(&two.data, &mut said);
        found
    });
    stop_workspace(&one.data, &mut said);
    stop_host(&mut said);
    super::stop_own_daemon(&mut drawn, term, &mut said);
    found.map(|()| said)
}

/// The data folder the app runs on, that the check's terminal daemon is in.
fn term_data(term: &Path) -> Result<PathBuf> {
    term.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "the terminal daemon's folder has no data folder".into())
}

/// The two hosts' projects, terminals and chat, the second away and back: the second host.
fn two_hosts(
    drawn: &mut Drawn,
    (here, there, again): (&Path, &Path, &Path),
    two: &Folder,
    said: &mut Vec<String>,
) -> Result<HostId> {
    kept::add_here(drawn, here, said)?;
    shell_on(drawn, HostId::This, "on-this-mac", said)?;
    said.push(format!("{}", drawn.save("this-mac.png")?.display()));

    let second = registered(drawn, two, said)?;
    let at = held_there(drawn, (second, two), there, "added-project.png", said)?;
    kept::one_project(drawn, (&Seat::here(here), &at), said)?;
    rows_until(drawn, (second, None), &[&at], said)?;
    let only = held_there(drawn, (second, two), again, "second-project.png", said)?;
    select_checkout(drawn, &at, there)?;
    shell_on(drawn, second, "on-second-mac", said)?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("second-terminal.png")?.display()));
    let chat = drawn.chat_sending_on(&at, prompt("Hello from the first Mac"))?;
    answered(drawn, second, &chat, None)?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("second-chat.png")?.display()));
    said.push(format!("{}", drawn.save("hosts.png")?.display()));

    stop_gateway(two)?;
    links_until(drawn, second, said, &[Link::Reconnecting, Link::Offline])?;
    rows_until(drawn, (second, Some("Offline")), &[&at, &only], said)?;
    shown_terminal(drawn)?;
    wait(drawn, "the second host's terminal to keep its last frame", |text| {
        text.contains("on-second-mac")
    })?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("offline.png")?.display()));

    start_gateway(two)?;
    links_until(drawn, second, said, &[Link::Online])?;
    rows_until(drawn, (second, None), &[&at, &only], said)?;
    shown_terminal(drawn)?;
    focused(drawn)?;
    type_line(drawn, "echo back-on-second-mac")?;
    wait(drawn, "the second host's terminal to go on where it was", |text| {
        text.contains("on-second-mac") && text.lines().any(|line| line == "back-on-second-mac")
    })?;
    said.push(format!("{}", drawn.save("back.png")?.display()));
    let before = last_said(drawn, second, &chat);
    drawn.send_on(&second, &chat, prompt("Still there?"))?;
    answered(drawn, second, &chat, before.as_deref())?;
    new_worktree_on(drawn, (&at, "feat-remote"), said)?;
    in_focus(drawn)?;
    said.push(format!("{}", drawn.save("new-worktree.png")?.display()));
    said.push("the second host's panes stayed while it was away, and went on once back".into());
    Ok(second)
}

/// Selects the checkout at `root` of the project whose main checkout is `at`, and draws.
fn select_checkout(drawn: &mut Drawn, at: &Seat, root: &Path) -> Result<()> {
    if !drawn.select(at, root) {
        return Err(format!("{} isn't a checkout listed", root.display()));
    }
    drawn.draw()
}

/// Draws until the app follows the second host, as the first gateway's feed lists it.
fn registered(drawn: &mut Drawn, two: &Folder, said: &mut Vec<String>) -> Result<HostId> {
    let key: DeviceId = (Client::connect(&two.gateway).and_then(|mut client| client.status()))
        .map_err(|error| format!("the second gateway said nothing of itself: {error}"))?
        .device;
    let id = HostId::Member(key);
    wait_until(drawn, "the first gateway's feed to list the second host", |drawn| {
        Ok(drawn.cx.read(|cx| Hosts::global(cx).get(&id).is_some()))
    })?;
    let (this, member) = drawn.cx.read(|cx| (host_named(HostId::This, cx), host_named(id, cx)));
    said.push(format!("the app follows {this}'s gateway, and holds {member} as a host"));
    Ok(id)
}

/// A worktree called `name` of `project` made on its host, through its workspace service, and
/// shown: the worktree.
fn new_worktree_on(
    drawn: &mut Drawn,
    (project, name): (&Seat, &str),
    said: &mut Vec<String>,
) -> Result<koyo_git::Worktree> {
    let shell = drawn.shell.downgrade();
    let folder = (project.path.file_name()).map(|folder| folder.to_string_lossy().into_owned());
    let folder = folder.ok_or("the project's folder has no name")?;
    let reading = drawn.cx.update(|cx| crate::new_worktree::read_branches(project.clone(), &folder, cx));
    let mut bases = None;
    drawn.finish(PATIENCE, async { bases = Some(reading.await) })?;
    let bases = bases.ok_or("no branches were read")??;
    let base = bases.default.or_else(|| bases.branches.first().cloned());
    let base = base.ok_or("the second host's project has no branch to start from")?;
    let request = crate::new_worktree::request(name.into(), base, false, bases.prefix, bases.folder);
    let (on, project) = (project.host, project.clone());
    let creating = drawn.cx.update(|cx| crate::new_worktree::create(shell, project, request, true, cx));
    let mut made = None;
    drawn.finish(PATIENCE, async { made = Some(creating.await) })?;
    let made = made.ok_or("no worktree was made")??;
    let host = drawn.cx.read(|cx| host_named(on, cx));
    said.push(format!("a worktree made on {host}, at {}", made.path.display()));
    Ok(made)
}

/// A new terminal in the checkout selected, which is on `host`, at its prompt, `echo`ing `word`:
/// its handle on that host.
fn shell_on(
    drawn: &mut Drawn,
    host: HostId,
    word: &str,
    said: &mut Vec<String>,
) -> Result<Handle> {
    act(drawn, Box::new(NewTerminal))?;
    wait(drawn, "the prompt", |text| !text.trim().is_empty())?;
    let shell = drawn.shell.clone();
    let shown = drawn.cx.read(|cx| {
        let shell = shell.read(cx);
        let (on, handle) = shell.terminals.terminal_of(shell.shown()?.0)?;
        Some((on, handle.clone()))
    });
    let handle = match shown {
        Some((on, handle)) if on == host => handle,
        other => return Err(format!("the new terminal is {other:?}, not one on {host:?}")),
    };
    holds(drawn, "the new shell to be at its prompt", |state| {
        state.status == Status::Idle && state.reason == "prompt"
    })?;
    focused(drawn)?;
    type_line(drawn, &format!("echo {word}"))?;
    wait(drawn, "echo's output", |text| text.lines().any(|line| line == word))?;
    let name = drawn.cx.read(|cx| host_named(host, cx));
    said.push(format!("a terminal opened on {name}, by its daemon, as {handle}"));
    Ok(handle)
}

/// Shows the selected checkout's terminal tab.
fn shown_terminal(drawn: &mut Drawn) -> Result<()> {
    let shell = drawn.shell.clone();
    let id = drawn.cx.read(|cx| {
        let workspace = &shell.read(cx).workspace;
        let (_, id) = workspace.terminal_tabs().find(|(unit, _)| {
            (workspace.branch()).is_some_and(|branch| branch.id == unit.id)
        })?;
        Some(id)
    });
    let shown = id.is_some_and(|id| drawn.show_pane(|found| found.terminal() == Some(id)));
    shown.then_some(()).ok_or_else(|| "the checkout has no terminal tab".into())
}

/// What `host`'s chat `id` last said, and when, as its host says, once it's said anything.
fn last_said(drawn: &mut Drawn, host: HostId, id: &ThreadId) -> Option<String> {
    let shell = drawn.shell.clone();
    drawn.cx.read(|cx| {
        let chats = shell.read(cx).chat_tabs.of(&host)?.read(cx);
        let summary = chats.summary(id).filter(|summary| !summary.at_work())?;
        let said = summary.said.as_ref()?;
        Some(format!("{said} at {:?}", summary.updated_at))
    })
}

/// Draws until `host`'s chat `id` has answered since it last said `before`, as its host says.
fn answered(drawn: &mut Drawn, host: HostId, id: &ThreadId, before: Option<&str>) -> Result<()> {
    (drawn.until(PATIENCE, |drawn| {
        let now = last_said(drawn, host, id);
        Ok(now.is_some() && now.as_deref() != before)
    }))
    .map_err(|error| format!("the chat on the second host didn't answer: {error}"))
}

/// Has the tab that took another's place come into focus (`shell/into_focus.rs`): its fade asks
/// for frames, which a window off screen isn't given, so the window is drawn anew once it's over.
fn in_focus(drawn: &mut Drawn) -> Result<()> {
    drawn.rest(FADE);
    let window = drawn.window;
    (drawn.cx.update_window(window, |_, window, _| window.refresh()))
        .map_err(|error| error.to_string())?;
    drawn.draw()
}

/// Draws until `host`'s link has gone through `links` in order, saying each.
fn links_until(
    drawn: &mut Drawn,
    host: HostId,
    said: &mut Vec<String>,
    links: &[Link],
) -> Result<()> {
    let mut seen = Vec::new();
    (drawn.until(PATIENCE, |drawn| {
        let now = drawn.cx.read(|cx| Hosts::global(cx).get(&host).and_then(Host::link));
        if let Some(now) = now.filter(|now| seen.last() != Some(now)) {
            seen.push(now);
        }
        Ok(seen.ends_with(links))
    }))
    .map_err(|error| format!("the link went {seen:?}, not to {links:?}: {error}"))?;
    let name = drawn.cx.read(|cx| host_named(host, cx));
    let labels: Vec<String> = (links.iter())
        .map(|link| link.said().map_or("online".to_owned(), |said| said.words))
        .collect();
    said.push(format!("{name}'s link: {}", labels.join(", then ")));
    Ok(())
}

pub(super) fn host_named(id: HostId, cx: &gpui_kit::App) -> String {
    let hosts = Hosts::global(cx);
    (hosts.get(&id).unwrap_or(hosts.this()).name()).to_owned()
}
