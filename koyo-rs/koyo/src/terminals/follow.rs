//! Each host's terminals as the window follows them (`docs/remote.md` 6.1, 6.8): its daemon's
//! client, as the hosts registry gives it, what its daemon says of them, the task that keeps that
//! current (`watch.rs`), the checkouts whose terminals were brought back from its list
//! (`restore.rs`), its chats' terminals being closed (`chat.rs`), and the theme on its way to it.
//! The window follows the registry: a member is reached as it's registered, so its link is
//! known, and let go of as it leaves. This machine's terminals are reached when the window first
//! needs them, as a daemon only starts then.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Context, Entity, SharedString, Task};
use koyo_term::{TermClient, TerminalView};
use koyo_term_control::{Handle, Theme};

use super::states::{State, States};
use super::Terminals;
use crate::hosts::{Host, Hosts};
use crate::place::HostId;
use crate::shell::Shell;
use crate::theme;

/// How long the theme stays the same before a daemon is told it.
const THEME_DELAY: Duration = Duration::from_millis(150);

/// A host's terminals, as the window follows them.
#[derive(Default)]
pub(crate) struct OfHost {
    /// Its daemon's client: none on this machine where Koyo's daemon can't be found.
    pub(super) client: Option<Arc<TermClient>>,
    /// What its daemon says of every terminal, and the task that keeps it current.
    pub(super) states: States,
    pub(super) watching: Option<Task<()>>,
    /// Its checkouts whose terminals were brought back from a list it gave, so they're brought
    /// back once.
    pub(super) restored: HashSet<PathBuf>,
    /// The chats' terminals being closed there, until it says each is gone.
    pub(super) ending: HashSet<Handle>,
    /// The theme's send to its daemon, waiting for the theme to settle.
    theme_send: Option<Task<()>>,
}

impl Terminals {
    pub(super) fn of(&self, host: &HostId) -> Option<&OfHost> {
        self.by_host.get(host)
    }

    pub(super) fn of_mut(&mut self, host: HostId) -> &mut OfHost {
        self.by_host.entry(host).or_default()
    }

    /// The client of `host`'s daemon.
    pub(super) fn client(&self, host: &HostId) -> Option<Arc<TermClient>> {
        self.of(host)?.client.clone()
    }

    /// What `host`'s daemon says of its terminals.
    pub(super) fn states(&self, host: &HostId) -> Option<&States> {
        self.of(host).map(|of| &of.states)
    }

    /// What `host`'s daemon says of terminal `handle`.
    pub(super) fn state(&self, host: &HostId, handle: &Handle) -> Option<&State> {
        self.states(host)?.get(handle)
    }

    /// What the daemon says of the terminal tab `id` shows.
    pub(super) fn state_of(&self, id: u64) -> Option<&State> {
        let (host, handle) = self.terminal_of(id)?;
        self.state(&host, handle)
    }

    /// Whether what `host`'s daemon says of its terminals is caught up (`states.rs`).
    pub(super) fn caught_up(&self, host: &HostId) -> bool {
        self.states(host).is_some_and(States::caught_up)
    }

    /// Whether the terminals of `host`'s checkout at `worktree` were brought back.
    pub(super) fn restored(&self, host: HostId, worktree: &Path) -> bool {
        self.of(&host).is_some_and(|of| of.restored.contains(worktree))
    }

    /// Follows the hosts `registered`, each with its terminal client: a host gone is let go of,
    /// and one new or whose client changed starts over. The hosts it starts over with.
    fn follow(&mut self, registered: Vec<(HostId, Option<Arc<TermClient>>)>) -> Vec<HostId> {
        let ids: HashSet<HostId> = registered.iter().map(|(id, _)| *id).collect();
        self.by_host.retain(|id, _| ids.contains(id));
        let mut started = Vec::new();
        for (id, client) in registered {
            let of = self.of_mut(id);
            let same = match (&of.client, &client) {
                (Some(was), Some(is)) => Arc::ptr_eq(was, is),
                (was, is) => was.is_none() && is.is_none(),
            };
            if !same {
                *of = OfHost {
                    client,
                    ..OfHost::default()
                };
                started.push(id);
            }
        }
        started
    }

    /// Tells each terminal view what it says while its daemon can't be reached: a member's
    /// `Host::unreached`, as its chats say it; nothing on this machine, whose own daemon the view
    /// speaks of.
    pub(super) fn tell_unreached(&self, cx: &mut App) {
        let said: Vec<(Entity<TerminalView>, Option<SharedString>)> = (self.views.values())
            .map(|made| {
                let said = Hosts::global(cx).get(&made.host).and_then(Host::unreached);
                (made.view.clone(), said)
            })
            .collect();
        for (view, said) in said {
            view.update(cx, |view, cx| view.set_unreached(said, cx));
        }
    }

    /// Has each host's daemon tell every terminal's program the app's theme when it changed:
    /// once it settles, as dragging in the theme picker changes it at every frame.
    pub fn tell_theme(&mut self, cx: &App) {
        let look = theme::terminal::look(theme::palette(cx));
        let theme = Theme {
            foreground: look.foreground.into(),
            background: look.background.into(),
            dark: cx.theme().mode.is_dark(),
        };
        let executor = cx.background_executor();
        for of in self.by_host.values_mut() {
            let Some(client) = of.client.clone() else {
                continue;
            };
            if client.keep_theme(theme) {
                let settled = executor.timer(THEME_DELAY);
                of.theme_send = Some(executor.spawn(async move {
                    settled.await;
                    client.send_theme(theme);
                }));
            }
        }
    }
}

impl Shell {
    /// Follows the hosts as the registry has them now: their terminal daemons are told the
    /// theme, a member new to the window is reached, which lists its terminals, and each host
    /// has its chats (`chat/tabs.rs`).
    pub(crate) fn follow_hosts(&mut self, cx: &mut Context<Self>) {
        let registered = (Hosts::global(cx).all())
            .map(|host| (host.id(), host.terminals().cloned()))
            .collect();
        let started = self.terminals.follow(registered);
        self.terminals.tell_theme(cx);
        for host in started.into_iter().filter(|host| !host.is_this()) {
            self.watch_terminals(host, cx);
        }
        self.chat_tabs.follow_hosts(cx);
        self.terminals.tell_unreached(cx);
        let known: Vec<HostId> = Hosts::global(cx).all().map(Host::id).collect();
        self.follow_hosts_projects(&known, cx);
        cx.notify();
    }
}
