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
use koyo_gateway_control::Service;
use koyo_term::Source;
use koyo_term_control::{ActorKind, Handle, NameFrom, TerminalRecord, TerminalSummary};

use super::watch::Listed;
use super::{Terminals, new_shell, open_request};
use crate::hosts::{self, Heard, Hosts};
use crate::model::BranchUnit;
use crate::place::{HostId, Seat};
use crate::shell::Shell;

impl Terminals {
    /// The terminal tab `id` shows as the window keeps it for the next one: its handle, its name
    /// and where its name came from, once the daemon runs it.
    pub(crate) fn kept(&self, id: u64) -> Option<(&Handle, &str, NameFrom)> {
        match &self.sources.get(&id)?.source {
            Source::Existing {
                handle,
                name,
                name_from,
            } => Some((handle, name, *name_from)),
            Source::Open(_) => None,
        }
    }

    /// `host`'s terminal `handle` was renamed `to`: the tab that shows it keeps its name, as the
    /// daemon does, given it when it's another (`TerminalRecord::give_name`).
    pub(super) fn renamed(&mut self, host: HostId, handle: &Handle, to: &str) {
        let Some(id) = self.tab_of(host, handle) else {
            return;
        };
        let Some(shown) = self.sources.get_mut(&id) else {
            return;
        };
        if let Source::Existing {
            name, name_from, ..
        } = &mut shown.source
            && name != to
        {
            to.clone_into(name);
            *name_from = NameFrom::Given;
        }
    }

    /// A tab for `host`'s terminal `handle`, called `name` from `name_from`, that the window
    /// showed when it was last open: it shows that terminal again, if the host's list says it
    /// still runs.
    pub(crate) fn bring_back(
        &mut self,
        host: HostId,
        handle: Handle,
        (name, name_from): (String, NameFrom),
    ) -> u64 {
        let source = Source::Existing {
            handle,
            name,
            name_from,
        };
        let id = self.add(host, source);
        self.unconfirmed.insert(id);
        id
    }

    /// The host's list has the terminal of tab `tab`, which was waiting for it: from now on the
    /// tab shows `source`. A shell to run again leaves the view made for the terminal that
    /// ended, if the tab was drawn already, so the next draw makes one for it.
    fn confirm(&mut self, tab: u64, source: Source) {
        if !self.unconfirmed.remove(&tab) {
            return;
        }
        if matches!(source, Source::Open(_)) {
            self.views.remove(&tab);
        }
        if let Some(shown) = self.sources.get_mut(&tab) {
            shown.source = source;
        }
    }
}

impl Shell {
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
                hosts::heard(cx, &host, Service::Terminals, Heard::Up);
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
                hosts::heard(cx, &host, Service::Terminals, Heard::Failed);
                return false;
            }
            Listed::Failed(error) => {
                log::warn!("couldn't list the terminals of {host:?}: {error}");
                hosts::heard(cx, &host, Service::Terminals, Heard::Failed);
                return true;
            }
        }
        self.terminals.of_mut(host).restored.extend(fresh);
        false
    }

    /// Takes in `host`'s list of `terminals`: those that run in the `fresh` checkouts no tab
    /// shows get tabs, as do the person's shells a daemon restart ended, which run again; the
    /// panes waiting for the list keep the terminals it has, running or ended, and leave for
    /// those it doesn't. A terminal that ended keeps its tab, which follows it once it's run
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
            let Some(worktree) = record
                .worktree
                .as_ref()
                .map(|worktree| worktree.path.clone())
            else {
                continue;
            };
            let name = record.name.clone();
            if record.chat.is_some() {
                self.chat_listed(host, &record);
                continue;
            }
            let shown = Source::Existing {
                handle: record.handle.clone(),
                name: name.clone(),
                name_from: record.name_from,
            };
            let (source, new_in) = match record.exit {
                None => (shown, fresh),
                Some(exit)
                    if exit.daemon_restart
                        && record.command.is_empty()
                        && record.created_by.kind == ActorKind::Human =>
                {
                    let again = Source::Open(Box::new(open_request(&worktree, name.clone())));
                    (again, fresh)
                }
                Some(_) => (shown, &[][..]),
            };
            let handle = Some(&record.handle);
            self.place_terminal(host, new_in, &worktree, handle, (source, name));
        }
        for ended in self.unlisted_but_chats(host) {
            self.workspace.close_terminal_pane(ended);
        }
        cx.notify();
    }

    /// `host`'s panes waiting for its list whose terminals it didn't list, but the chats': a
    /// chat's pane stays, and opens its chat again once it's shown.
    fn unlisted_but_chats(&mut self, host: HostId) -> Vec<u64> {
        let chats: HashSet<u64> = (self.workspace.cli_chats())
            .map(|(_, chat)| chat.terminal)
            .collect();
        let unlisted: Vec<u64> = (self.terminals.unconfirmed.iter().copied())
            .filter(|id| self.terminals.host_of(*id) == Some(host))
            .collect();
        for id in &unlisted {
            self.terminals.unconfirmed.remove(id);
        }
        let (chats, others): (Vec<u64>, Vec<u64>) =
            unlisted.into_iter().partition(|id| chats.contains(id));
        for chat in chats {
            self.terminals.forget_source(chat);
        }
        others
    }

    /// Gives `host`'s terminal `handle` of the checkout at `worktree`, called `name`, its place:
    /// the pane waiting for it shows `source`, where it was; else, in one of the `fresh`
    /// checkouts, it gets a tab after the others. A terminal a tab shows already, as an agent's
    /// may have got one as it opened, keeps that tab.
    fn place_terminal(
        &mut self,
        host: HostId,
        fresh: &[PathBuf],
        worktree: &Path,
        handle: Option<&Handle>,
        (source, name): (Source, String),
    ) {
        if let Some(tab) = handle.and_then(|handle| self.terminals.tab_of(host, handle)) {
            self.terminals.confirm(tab, source);
        } else if fresh.iter().any(|fresh| fresh == worktree) {
            let id = self.terminals.add(host, source);
            let at = Seat {
                host,
                path: worktree.to_path_buf(),
            };
            self.workspace.add_terminal_tab(&at, id, name.into(), false);
        }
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
        let source = Source::Existing {
            handle: record.handle.clone(),
            name: record.name.clone(),
            name_from: record.name_from,
        };
        if let Some(tab) = self.terminals.tab_of(host, &record.handle) {
            return self.terminals.confirm(tab, source);
        }
        let brought_back = (self.workspace.cli_chats())
            .any(|(unit, pane)| unit.host == host && pane.chat.id == chat.id);
        let of = self.terminals.of(&host);
        let ending = of.is_some_and(|of| of.ending.contains(&record.handle));
        if brought_back || ending || self.terminals.opening(host, &record.name) {
            return;
        }
        let Some(path) = record.worktree.as_ref().map(|worktree| worktree.path.clone()) else {
            return;
        };
        let id = self.terminals.add(host, source);
        let at = Seat { host, path };
        if (self.workspace).add_cli_chat_tab(&at, chat.clone(), id, false).is_none() {
            self.terminals.forget_source(id);
        }
    }

    /// Tabs for the person's shells this machine's registry remembers in the `fresh` checkouts,
    /// read as written, since another build wrote it: what replacing its daemon brings back.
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
            let Some(name) = record["name"].as_str().filter(|_| shell) else {
                continue;
            };
            let name_from = if record["name_from"] == "made" {
                NameFrom::Made
            } else {
                NameFrom::Given
            };
            let request = Source::Open(Box::new(new_shell(&worktree, name.to_owned(), name_from)));
            let handle = record["handle"]
                .as_str()
                .map(|handle| Handle(handle.to_owned()));
            let named = (request, name.to_owned());
            self.place_terminal(HostId::This, fresh, &worktree, handle.as_ref(), named);
        }
        self.unlisted_but_chats(HostId::This);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
