//! Window pipes (`docs/cloud.md`; D-38 design 1.1 hop 3, 3.3): a host asks the window that acts
//! for one of its chats to serve a pipe a container's process opened for it (`pipe.wanted`).
//! The window checks it serves the same window tools, that it shows the pipe's worktree on that
//! host and knows the chat there, then dials the host back, one pipe at a time for each host, and
//! hands the connection to app control (`Served`), which can't be reached from here; or refuses
//! it (`pipe.refuse`). Which window acts the host tells from what the windows say they show: a
//! CLI chat's pane is told it shows as it comes (`cli.open`), as it comes back with the
//! connection or the window's launch (`resume`, no act), and as no pane does (`cli.close`).

use std::cmp::Ordering;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, Global};
use koyo_agent::client;
use koyo_agent::protocol::cli::ForgetParams;
use koyo_agent::protocol::ids::CliChatId;
use koyo_agent::protocol::methods::{ClientKind, CliClose, CliOpen, HelloParams, PipeRefuse, PipeServe};
use koyo_agent::protocol::pipes::{CliOpenParams, PipeId, PipeParams, RefuseParams, Wanted};
use koyo_agent::protocol::wire::{ErrorCode, WireError};
use koyo_frame::Stream;

use super::tabs::ChatTabs;
use super::{Chats, logged};
use crate::hosts::{Host, Hosts};
use crate::model::Workspace;
use crate::place::{HostId, Seat};
use crate::shell::Shell;

/// A window pipe checked and dialed back: the connection, what was read of it with the answer
/// that made it a pipe, and the seat and chat it's for.
pub(crate) struct Served {
    pub stream: Box<dyn Stream>,
    pub read: Vec<u8>,
    pub seat: Seat,
    pub chat: PipeParams,
}

/// How a window pipe is served.
type Serve = Rc<dyn Fn(Served, &mut App)>;

/// What serves the window pipes: app control.
struct Serving(Serve);

impl Global for Serving {}

/// Has `serve` serve every window pipe from now on.
pub(crate) fn serve_pipes_with(cx: &mut App, serve: impl Fn(Served, &mut App) + 'static) {
    cx.set_global(Serving(Rc::new(serve)));
}

/// What a host's chats keep of its window pipes and its CLI chats' panes.
#[derive(Default)]
pub(super) struct Pipes {
    /// The pipes asked for and checked, waiting to be dialed, in turn.
    waiting: VecDeque<(Wanted, Seat)>,
    dialing: bool,
    /// The CLI chats the host was told a pane shows.
    shown: HashSet<String>,
}

impl Shell {
    /// `host` asks for a window pipe: dialed in its turn once checked, else refused.
    pub(super) fn pipe_wanted(&mut self, host: HostId, wanted: &Wanted, cx: &mut Context<Self>) {
        let Some(chats) = self.chat_tabs.of(&host).cloned() else {
            return;
        };
        let checked = checked(&self.workspace, host, wanted, chats.read(cx));
        chats.update(cx, |chats, cx| match checked {
            Ok(seat) => chats.dial(wanted.clone(), seat, cx),
            Err(error) => chats.refuse(&wanted.pipe, error, cx),
        });
    }
}

/// The seat of the pipe `wanted` asks of `host`, whose chats are `chats`, once it's checked:
/// the window serves the same window tools, shows that worktree of the host's, and knows the
/// chat in it.
fn checked(workspace: &Workspace, host: HostId, wanted: &Wanted, chats: &Chats) -> Result<Seat, WireError> {
    if wanted.catalog != koyo_app_control::catalog_digest() {
        return Err(behind(&wanted.release));
    }
    let seat = Seat {
        host,
        path: PathBuf::from(&wanted.worktree),
    };
    if workspace.unit_at(&seat).is_none() {
        return Err(refusal(ErrorCode::NotFound, "Koyo's window doesn't show that worktree.", false));
    }
    let known = match &wanted.chat {
        PipeParams::Chat(id) => (chats.summary(id)).is_some_and(|summary| Path::new(&summary.cwd) == seat.path),
        PipeParams::CliChat(id) => workspace.cli_chats_on(&seat).any(|pane| pane.chat.id == id.0),
    };
    if !known {
        let unknown = "Koyo's window doesn't know that chat in that worktree yet; try again in a moment.";
        return Err(refusal(ErrorCode::NotFound, unknown, true));
    }
    Ok(seat)
}

/// Why a process of the release `theirs`, whose window tools aren't this build's, is refused:
/// the side behind, by release.
fn behind(theirs: &str) -> WireError {
    let ours = env!("CARGO_PKG_VERSION");
    let message = match release(ours).cmp(&release(theirs)) {
        Ordering::Less => format!(
            "This Mac's Koyo {ours} is behind the server's {theirs}, and its window tools differ: update Koyo on this Mac."
        ),
        Ordering::Greater => format!(
            "The server's Koyo {theirs} is behind this Mac's {ours}, and its window tools differ: update Koyo on the server."
        ),
        Ordering::Equal => format!(
            "This Mac and the server run different builds of Koyo {ours}, whose window tools differ: run one build on both."
        ),
    };
    refusal(ErrorCode::DaemonVersionMismatch, message, false)
}

/// A release's numbers, in order, as `0.2.0` reads.
fn release(release: &str) -> Vec<u64> {
    (release.split(|c: char| !c.is_ascii_digit()))
        .map_while(|part| part.parse().ok())
        .collect()
}

fn refusal(code: ErrorCode, message: impl Into<String>, retryable: bool) -> WireError {
    WireError {
        code,
        message: message.into(),
        retryable,
    }
}

impl Chats {
    /// Refuses the pipe `pipe`, for `error`.
    fn refuse(&self, pipe: &str, error: WireError, cx: &mut Context<Self>) {
        let params = RefuseParams {
            pipe: pipe.to_owned(),
            error,
        };
        logged(self.ordered::<PipeRefuse>(params), "refusing a window pipe", cx);
    }

    /// Dials the host back for `wanted`, checked for `seat`, once the pipes before it are.
    fn dial(&mut self, wanted: Wanted, seat: Seat, cx: &mut Context<Self>) {
        self.pipes.waiting.push_back((wanted, seat));
        self.next_dial(cx);
    }

    fn next_dial(&mut self, cx: &mut Context<Self>) {
        if self.pipes.dialing {
            return;
        }
        let Some((wanted, seat)) = self.pipes.waiting.pop_front() else {
            return;
        };
        let Some(dial) = Hosts::global(cx).get(&self.on).and_then(Host::dial_chats) else {
            let unreached = "This Mac can't reach the server's agent host to serve the pipe.";
            self.refuse(&wanted.pipe, refusal(ErrorCode::AppNotRunning, unreached, true), cx);
            return self.next_dial(cx);
        };
        self.pipes.dialing = true;
        let hello = HelloParams::new(ClientKind::App, env!("CARGO_PKG_VERSION"));
        let pipe = PipeId {
            pipe: wanted.pipe.clone(),
        };
        let dialing = cx.background_spawn(async move { client::piped::<PipeServe, _>(dial()?, &hello, &pipe) });
        cx.spawn(async move |chats, cx| {
            let piped = dialing.await;
            chats
                .update(cx, |chats, cx| {
                    chats.pipes.dialing = false;
                    match piped {
                        Ok(piped) => serve(
                            Served {
                                stream: Box::new(piped.stream),
                                read: piped.read,
                                seat,
                                chat: wanted.chat,
                            },
                            cx,
                        ),
                        Err(error) => log::warn!("a window pipe wasn't served: {error}"),
                    }
                    chats.next_dial(cx);
                })
                .ok();
        })
        .detach();
    }

    /// A pane shows CLI chat `chat` now, or none does: the host is told, as it comes back with
    /// the connection or the window's launch when `resume`, which is no act on it.
    pub(super) fn cli_shown(&mut self, chat: &str, shown: bool, resume: bool, cx: &mut Context<Self>) {
        let id = CliChatId(chat.to_owned());
        if shown {
            self.pipes.shown.insert(chat.to_owned());
            let params = CliOpenParams { chat: id, resume };
            logged(self.ordered::<CliOpen>(params), "telling the host a CLI chat shows", cx);
        } else if self.pipes.shown.remove(chat) {
            logged(self.ordered::<CliClose>(ForgetParams { chat: id }), "telling the host a CLI chat shows no more", cx);
        }
    }

    /// The connection came back: the host hears again of every CLI chat a pane shows.
    pub(super) fn reshow_clis(&mut self, cx: &mut Context<Self>) {
        for chat in self.pipes.shown.clone() {
            self.cli_shown(&chat, true, true, cx);
        }
    }
}

/// Has app control serve `served`; dropped while nothing serves pipes, as in a test without it.
fn serve(served: Served, cx: &mut App) {
    if let Some(Serving(serving)) = cx.try_global::<Serving>() {
        let serving = Rc::clone(serving);
        serving(served, cx);
    }
}

/// The CLI chats panes show, by host, that their hosts are told of.
#[derive(Default)]
pub(super) struct ClisShown {
    pub(super) told: HashSet<(HostId, String)>,
    /// Those the window brought back at launch, whose first showing is no act on them.
    back: HashSet<(HostId, String)>,
}

impl ChatTabs {
    /// A pane the window brought back shows `host`'s CLI chat `chat`: its host hears it shows
    /// again, which is no act on it.
    pub(crate) fn bring_back_cli(&mut self, host: HostId, chat: &str) {
        self.clis.back.insert((host, chat.to_owned()));
    }

    /// Tells each host of the CLI chats its panes came to show and no longer show.
    pub(super) fn tell_clis(&mut self, workspace: &Workspace, cx: &mut Context<Shell>) {
        let shown: HashSet<(HostId, String)> = (workspace.cli_chats())
            .map(|(unit, pane)| (unit.host, pane.chat.id.clone()))
            .collect();
        if shown == self.clis.told {
            return;
        }
        let gone: Vec<(HostId, String)> = self.clis.told.difference(&shown).cloned().collect();
        let new: Vec<(HostId, String)> = shown.difference(&self.clis.told).cloned().collect();
        for (host, chat, now) in (gone.into_iter().map(|(host, chat)| (host, chat, false)))
            .chain(new.into_iter().map(|(host, chat)| (host, chat, true)))
        {
            let resume = now && self.clis.back.remove(&(host, chat.clone()));
            if let Some(chats) = self.of(&host).cloned() {
                chats.update(cx, |chats, cx| chats.cli_shown(&chat, now, resume, cx));
            }
        }
        self.clis.told = shown;
    }
}
