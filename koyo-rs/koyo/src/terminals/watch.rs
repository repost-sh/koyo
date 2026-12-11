//! The app follows what each host's daemon says of its terminals (`docs/terminals.md` 7.4, 9;
//! `docs/remote.md` 6.3, 6.8): its list, then its events, into the host's states, which are
//! caught up from each list until its connection ends. The list is asked for until it lands, each
//! wait longer while the host can't be reached and none longer than until it's back
//! (`hosts::Retry`), and again once the connection
//! ends, or one is made while the states are behind; how each attempt went is told to the hosts
//! registry, which says how the host's link stands. Only a list that landed says a terminal is
//! gone: a host that can't be reached keeps its panes, whose views show their last frame, until
//! it's back and its list lands (`restore.rs`).
//!
//! A terminal an agent opens, or Koyo itself, as a Cloud worktree's process, gets a tab of its
//! checkout, which doesn't take the focus, and a terminal closed in a daemon takes its tab with
//! it, drawn or not. With no daemon running on
//! this machine as the list is asked for, the app hears nothing of it until it next asks it
//! something: a daemon only an agent's `koyo mcp` started runs terminals the window hasn't heard
//! of, and a caller naming one of them (`control/auth.rs`) has the window take it in and follow
//! the daemon from then on.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, WeakEntity};
use koyo_gateway_control::Service;
use koyo_term::{Notice, OwnTerminals, Source, TermClient};
use koyo_term_control::{
    ActorKind, ClientError, ErrorCode, Event, EventKind, ProtocolError, RequestBody,
    ResponseBody, TerminalRecord, TerminalSummary,
};

use super::states::{Change, NOTICE_SECS};
use crate::hosts::{self, Heard, Hosts, REACHING, Retry};
use crate::place::{HostId, Seat};
use crate::shell::Shell;

/// What asking a host's daemon for its terminals came to.
pub(super) enum Listed {
    /// Its list, given on the connection open now.
    Terminals(Vec<TerminalSummary>),
    /// This machine runs no daemon and remembers no terminal: it has none.
    NoDaemon,
    /// This machine's daemon is another build's, which lists nothing of this build's.
    OtherBuild(String),
    /// The daemon speaks another protocol: nothing to ask it until one side is updated.
    Behind(ClientError),
    /// It couldn't be reached, or didn't answer with its list.
    Failed(ClientError),
}

impl Listed {
    /// Asks `client`'s daemon; this machine's, `own`, is started for it only when its registry
    /// remembers terminals to bring back. Blocks.
    fn asked(client: &TermClient, own: Option<&OwnTerminals>) -> Listed {
        let list = RequestBody::ListTerminals {
            worktree: None,
            status: None,
        };
        let answered = match own {
            Some(own) if !own.daemon().remembers() => own.request_if_running(list),
            _ => client.request(list).map(Some),
        };
        match answered {
            Ok(Some(ResponseBody::Terminals { terminals })) => Listed::Terminals(terminals),
            Ok(None) => Listed::NoDaemon,
            Ok(Some(other)) => Listed::Failed(ClientError::Protocol(ProtocolError::new(
                ErrorCode::Internal,
                format!("the daemon answered the list with something else: {other:?}"),
            ))),
            Err(ClientError::OtherBuild(which)) => Listed::OtherBuild(which),
            Err(error @ ClientError::Behind(_)) => Listed::Behind(error),
            Err(error) => Listed::Failed(error),
        }
    }
}

/// How the window asks a host's daemon for its terminals: this machine's through the app's own
/// terminals, a member's through a client that only connects.
#[derive(Clone)]
struct Lister {
    host: HostId,
    client: Arc<TermClient>,
    own: Option<OwnTerminals>,
}

impl Lister {
    async fn list(&self, cx: &mut AsyncApp) -> Listed {
        let (client, own) = (Arc::clone(&self.client), self.own.clone());
        cx.background_spawn(async move { Listed::asked(&client, own.as_ref()) })
            .await
    }

    /// Asks for the list after `first`, then again, each wait longer, until it lands or there's
    /// no use asking; false once the window is gone.
    async fn until_listed(
        &self,
        this: &WeakEntity<Shell>,
        first: Duration,
        cx: &mut AsyncApp,
    ) -> bool {
        if !first.is_zero() {
            cx.background_executor().timer(first).await;
        }
        let mut retry = cx.update(|cx| Retry::of(&self.host, cx));
        loop {
            let listed = self.list(cx).await;
            match this.update(cx, |this, cx| this.listed(self.host, listed, cx)) {
                Ok(true) => retry.wait(cx).await,
                Ok(false) => return true,
                Err(_) => return false,
            }
        }
    }
}

impl Shell {
    /// Starts following `host`'s terminals, once: its list until it lands, then its events.
    pub(super) fn watch_terminals(&mut self, host: HostId, cx: &mut Context<Self>) {
        if (self.terminals.of(&host)).is_none_or(|of| of.watching.is_some()) {
            return;
        }
        let Some(lister) = self.lister(host, cx) else {
            return;
        };
        let mut inbox = lister.client.subscribe();
        let task = cx.spawn(async move |this, cx| {
            if !lister.until_listed(&this, Duration::ZERO, cx).await {
                return;
            }
            while let Some(notice) = inbox.next().await {
                let going = match notice {
                    Notice::Event(event) => (this.update(cx, |this, cx| {
                        this.terminal_notice(host, &event, cx);
                    }))
                    .is_ok(),
                    Notice::Disconnected => {
                        let lost = this.update(cx, |this, cx| this.lost_terminals(host, cx));
                        lost.is_ok() && lister.until_listed(&this, REACHING.first(), cx).await
                    }
                    Notice::Reachable => {
                        match this.read_with(cx, |this, _| this.terminals.caught_up(&host)) {
                            Ok(true) => true,
                            Ok(false) => lister.until_listed(&this, Duration::ZERO, cx).await,
                            Err(_) => false,
                        }
                    }
                };
                if !going {
                    break;
                }
            }
        });
        self.terminals.of_mut(host).watching = Some(task);
    }

    fn lister(&self, host: HostId, cx: &App) -> Option<Lister> {
        let client = self.terminals.client(&host)?;
        let own = (host.is_this())
            .then(|| Hosts::global(cx).own_terminals().cloned())
            .flatten();
        Some(Lister { host, client, own })
    }

    /// Has `host`'s list asked for now: by starting to follow it, or, while it's followed
    /// already, once more, its watch asking again should the connection be gone.
    pub(super) fn list_terminals(&mut self, host: HostId, cx: &mut Context<Self>) {
        if (self.terminals.of(&host)).is_some_and(|of| of.watching.is_none()) {
            return self.watch_terminals(host, cx);
        }
        let Some(lister) = self.lister(host, cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let answer = lister.list(cx).await;
            this.update(cx, |this, cx| this.listed(host, answer, cx)).ok();
        })
        .detach();
    }

    /// The connection to `host`'s daemon ended: what's known of its terminals may miss what
    /// happened since, so its panes wait for the list it gives once it's back.
    pub(super) fn lost_terminals(&mut self, host: HostId, cx: &mut Context<Self>) {
        self.terminals.of_mut(host).states.fell_behind();
        let waiting: Vec<u64> = (self.workspace.terminal_tabs())
            .map(|(_, id)| id)
            .filter(|id| matches!(self.terminals.terminal_of(*id), Some((on, _)) if on == host))
            .collect();
        self.terminals.unconfirmed.extend(waiting);
        hosts::heard(cx, &host, Service::Terminals, Heard::Ended);
    }

    pub(super) fn terminal_notice(&mut self, host: HostId, event: &Event, cx: &mut Context<Self>) {
        match &event.kind {
            EventKind::Opened { terminal }
                if matches!(terminal.created_by.kind, ActorKind::Agent | ActorKind::System) =>
            {
                self.reveal(host, terminal, cx);
            }
            EventKind::Closed => {
                self.terminals.ended(host, &event.handle);
                if let Some(id) = self.terminals.tab_of(host, &event.handle) {
                    self.terminal_closed(id, cx);
                }
            }
            EventKind::Renamed { name, .. } => self.terminals.renamed(host, &event.handle, name),
            _ => {}
        }
        let states = &mut self.terminals.of_mut(host).states;
        let control = matches!(event.kind, EventKind::Control { .. });
        let before = control.then(|| states.takeover.clone());
        let change = states.apply(event);
        let after = states.takeover.clone();
        if change != Change::Nothing {
            self.type_waiting(cx);
        }
        let shown = match change {
            Change::Nothing => false,
            Change::Terminal => self.terminal_drawn(host, &event.handle),
            Change::Counts => true,
        };
        if shown {
            cx.notify();
        }
        if matches!(event.kind, EventKind::Closed) {
            self.forget_cli_chats_gone(cx);
        }
        if before.is_some_and(|before| after.is_some() && after != before) {
            cx.spawn(async move |this, cx| {
                let due = Duration::from_secs(NOTICE_SECS) + Duration::from_millis(100);
                cx.background_executor().timer(due).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
    }

    /// This machine's daemon runs `record`, a terminal the window hadn't heard of, which a
    /// caller named: the window takes it in, and follows the daemon from now on.
    pub(crate) fn terminal_heard(&mut self, record: &TerminalRecord, cx: &mut Context<Self>) {
        self.terminals.of_mut(HostId::This).states.upsert(record);
        self.list_terminals(HostId::This, cx);
        cx.notify();
    }
}

impl Shell {
    /// Adds a tab for `host`'s terminal `record` on its checkout, unless one shows it already.
    fn reveal(&mut self, host: HostId, record: &TerminalRecord, cx: &mut Context<Self>) {
        let Some(path) = (record.worktree.as_ref()).map(|worktree| worktree.path.clone()) else {
            return;
        };
        if self.terminals.tab_of(host, &record.handle).is_some() {
            return;
        }
        let source = Source::Existing {
            handle: record.handle.clone(),
            name: record.name.clone(),
            name_from: record.name_from,
        };
        let id = self.terminals.add(host, source);
        let title = record.name.clone().into();
        (self.workspace).add_terminal_tab(&Seat { host, path }, id, title, false);
        cx.notify();
    }
}
