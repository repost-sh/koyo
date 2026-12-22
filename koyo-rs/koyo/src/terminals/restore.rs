//! The terminals brought back as tabs: those each host's daemon keeps for its checkouts, the
//! first time a list of it lands, and the person's shells a daemon restart ended. A daemon of
//! another build lists nothing, so the shells the registry remembers get tabs that say so
//! (`docs/terminals.md` 5.1).
//!
//! The window brings its terminal panes back first, where they were (`shell/kept.rs`), each
//! showing the terminal it showed, by its host and its handle. A list the host gave on the
//! connection open now then says which of those its daemon still has: one it doesn't leaves its
//! pane, one that ended keeps it, as the same terminal run again by its handle is the pane's
//! again, and one running that no pane shows, opened while the window was closed, gets a tab
//! after the others. A host that can't be reached says nothing of them, so its panes stay as
//! they are and its checkouts wait to be restored until its list lands (`watch.rs`); so do the
//! panes of a host whose connection ended, as its daemon restarting ends it, until the list it
//! gives once it's back (`docs/remote.md` 6.3).

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::Context;
use koyo_term_control::{ActorKind, Handle, TerminalRecord, TerminalSummary};

use super::Terminals;
use super::open::Goes;
use super::states::checkout;
use super::watch::Listed;
use crate::hosts::{self, Daemon, Heard, Hosts};
use crate::model::{BranchUnit, TermRef};
use crate::place::{HostId, Seat};
use crate::shell::Shared;

impl Terminals {
    /// Whether `terminal`'s view runs it again by its handle once made, as it ended with the
    /// daemon it ran under.
    #[cfg(test)]
    pub(crate) fn respawns(&self, terminal: &TermRef) -> bool {
        self.respawning.contains(terminal)
    }

    /// `host`'s terminal `handle`, which the window showed when it was last open: it shows that
    /// terminal again, if the host's list says it still runs.
    pub(crate) fn bring_back(&mut self, host: HostId, handle: Handle) -> TermRef {
        let terminal = TermRef { host, handle };
        self.unconfirmed.insert(terminal.clone());
        terminal
    }

    /// The host's list has `terminal`, which was waiting for it: from now on its pane shows it,
    /// run again by its handle when it's to `respawn`, having ended with the daemon it ran under.
    /// Run again, the view made for the terminal that ended, if its tab was drawn already, goes, so
    /// the next draw makes one for it.
    fn confirm(&mut self, terminal: &TermRef, respawn: bool) {
        if self.unconfirmed.remove(terminal) && respawn {
            self.views.remove(terminal);
            self.respawning.insert(terminal.clone());
        }
    }
}

impl Shared {
    /// Brings back as tabs the terminals each host's daemon keeps for its checkouts listed for
    /// the first time, and runs again the person's shells a daemon restart ended, as each host's
    /// list lands.
    pub fn restore_terminals(&mut self, cx: &mut Context<Self>) {
        let hosts: BTreeSet<HostId> = (self.workspace.projects.iter())
            .flat_map(|project| project.branches.iter().map(BranchUnit::seat))
            .filter(|id| !self.terminals.restored(id.host, &id.path))
            .map(|id| id.host)
            .collect();
        for host in hosts {
            self.list_terminals(host, cx);
        }
    }

    /// `host`'s checkouts the window lists whose terminals weren't brought back yet.
    fn fresh_checkouts(&self, host: HostId) -> Vec<PathBuf> {
        (self.workspace.projects.iter())
            .flat_map(|project| project.branches.iter().map(BranchUnit::seat))
            .filter(|id| id.host == host && !self.terminals.restored(host, &id.path))
            .map(|id| id.path)
            .collect()
    }

    /// Takes in what asking `host` for its terminals came to, telling the hosts registry how it
    /// went: whether to ask again. A list that landed brings back the terminals of its checkouts
    /// not brought back yet and settles the panes waiting for it; one that didn't changes no
    /// pane.
    pub(super) fn listed(&mut self, host: HostId, listed: Listed, cx: &mut Context<Self>) -> bool {
        let fresh = self.fresh_checkouts(host);
        match listed {
            Listed::Terminals(terminals) => {
                hosts::heard(cx, &host, Daemon::Terminals, Heard::Up);
                let records = terminals.iter().map(|summary| summary.record.clone());
                self.terminals.of_mut(host).states.reset(records);
                self.take_terminals(host, &fresh, terminals, cx);
                self.forget_cli_chats_gone(cx);
            }
            Listed::NoDaemon => self.take_terminals(host, &fresh, Vec::new(), cx),
            Listed::OtherBuild(which) => {
                log::warn!("couldn't list the running terminals: {which}");
                self.add_remembered_shells(&fresh, cx);
            }
            Listed::Behind(error) => {
                log::warn!("couldn't list the terminals of {host:?}: {error}");
                hosts::heard(cx, &host, Daemon::Terminals, Heard::Failed);
                return false;
            }
            Listed::Failed(error) => {
                log::warn!("couldn't list the terminals of {host:?}: {error}");
                hosts::heard(cx, &host, Daemon::Terminals, Heard::Failed);
                return true;
            }
        }
        self.terminals.of_mut(host).restored.extend(fresh);
        false
    }

    /// Takes in `host`'s list of `terminals`, each called what the list says: those that run in
    /// the `fresh` checkouts no tab shows get tabs, as do the person's shells a daemon restart
    /// ended, which run again; the panes waiting for the list keep the terminals it has, running
    /// or ended, and leave for those it doesn't. A terminal that ended keeps its tab, which follows it once it's run
    /// again by the same handle, as whoever ran it before the daemon restarted may run it.
    pub(crate) fn take_terminals(
        &mut self,
        host: HostId,
        fresh: &[PathBuf],
        terminals: Vec<TerminalSummary>,
        cx: &mut Context<Self>,
    ) {
        for summary in terminals {
            let record = summary.record;
            self.terminals.of_mut(host).states.upsert(&record);
            let Some(worktree) = checkout(&record).map(Path::to_path_buf) else {
                continue;
            };
            if record.chat.is_some() {
                self.chat_listed(host, &record);
                continue;
            }
            let (respawn, new_in) = match record.exit {
                None => (false, fresh),
                Some(exit)
                    if exit.daemon_restart
                        && record.command.is_empty()
                        && record.created_by.kind == ActorKind::Human =>
                {
                    (true, fresh)
                }
                Some(_) => (false, &[][..]),
            };
            let terminal = TermRef {
                host,
                handle: record.handle,
            };
            if self.place_terminal(new_in, &worktree, &terminal, respawn) {
                self.retitle_tab(&terminal, cx);
            }
        }
        for ended in self.unlisted_but_chats(host) {
            self.workspace.let_go_terminal(&ended);
        }
        cx.notify();
    }

    /// `host`'s panes waiting for its list whose terminals it didn't list, but the chats': a
    /// chat's pane stays, and opens its chat again once it's shown.
    fn unlisted_but_chats(&mut self, host: HostId) -> Vec<TermRef> {
        let chats: HashSet<TermRef> = (self.workspace.cli_chats())
            .filter_map(|(_, chat)| chat.terminal.clone())
            .collect();
        let unlisted: Vec<TermRef> = (self.terminals.unconfirmed.iter())
            .filter(|terminal| terminal.host == host)
            .cloned()
            .collect();
        for terminal in &unlisted {
            self.terminals.unconfirmed.remove(terminal);
        }
        let (chats, others): (Vec<TermRef>, Vec<TermRef>) = unlisted
            .into_iter()
            .partition(|terminal| chats.contains(terminal));
        for chat in &chats {
            self.workspace.forget_cli_chat_terminal(chat);
        }
        others
    }

    /// Gives `terminal`, of the checkout at `worktree`, its place: the pane waiting for it shows
    /// it where it was; else, in one of the `fresh` checkouts, it gets a tab after the others. It's
    /// run again there when it's to `respawn`. Whether a pane showed it already, as an agent's may
    /// have got one as it opened.
    fn place_terminal(
        &mut self,
        fresh: &[PathBuf],
        worktree: &Path,
        terminal: &TermRef,
        respawn: bool,
    ) -> bool {
        if self.workspace.pane_of_terminal(terminal).is_some() {
            self.terminals.confirm(terminal, respawn);
            return true;
        }
        if fresh.iter().any(|fresh| fresh == worktree) {
            if respawn {
                self.terminals.respawning.insert(terminal.clone());
            }
            let at = Seat {
                host: terminal.host,
                path: worktree.to_path_buf(),
            };
            self.add_terminal_going(&at, terminal.clone(), (Goes::ToGroup, false));
        }
        false
    }

    /// Takes in a terminal `host` lists that draws a chat's CLI. One that runs keeps the pane
    /// waiting for it; with no pane, none opening it and none of its chat brought back, it gets
    /// one on its checkout, as the chat runs on whichever device opened it (`docs/remote.md`
    /// 6.3), unless it's one being closed. One that ended is left to its pane, which opens its
    /// chat again once it's shown (`unlisted_but_chats`).
    pub(super) fn chat_listed(&mut self, host: HostId, record: &TerminalRecord) {
        let (Some(chat), None) = (&record.chat, &record.exit) else {
            return;
        };
        let terminal = TermRef {
            host,
            handle: record.handle.clone(),
        };
        if self.workspace.pane_of_terminal(&terminal).is_some() {
            return self.terminals.confirm(&terminal, false);
        }
        let brought_back = (self.workspace.cli_chats())
            .any(|(unit, pane)| unit.host == host && pane.chat.id == chat.id);
        let of = self.terminals.of(&host);
        let ending = of.is_some_and(|of| of.ending.contains(&record.handle));
        if brought_back || ending || self.terminals.opening(host, chat) {
            return;
        }
        let Some(path) = checkout(record).map(Path::to_path_buf) else {
            return;
        };
        let at = Seat { host, path };
        (self.workspace).add_cli_chat_tab(&at, chat.clone(), Some(terminal), false);
    }

    /// Tabs for the person's shells this machine's registry remembers in the `fresh` checkouts,
    /// read as written, since another build wrote it: what replacing its daemon brings back, each
    /// run again by its handle once this build's daemon runs.
    fn add_remembered_shells(&mut self, fresh: &[PathBuf], cx: &mut Context<Self>) {
        let Some(own) = Hosts::global(cx).own_terminals().cloned() else {
            return;
        };
        for record in own.daemon().remembered() {
            let worktree = record["worktree"]["path"].as_str().map(PathBuf::from);
            let Some(worktree) = worktree else {
                continue;
            };
            let shell = record["command"].as_array().is_some_and(Vec::is_empty)
                && record["created_by"]["kind"] == "human"
                && (record["exit"].is_null() || record["exit"]["daemon_restart"] == true);
            if !shell {
                continue;
            }
            let Some(handle) = (record["handle"].as_str()).map(|handle| Handle(handle.to_owned()))
            else {
                continue;
            };
            let terminal = TermRef {
                host: HostId::This,
                handle,
            };
            self.place_terminal(fresh, &worktree, &terminal, true);
        }
        self.unlisted_but_chats(HostId::This);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
