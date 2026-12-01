//! The terminals that draw a chat's CLI (`docs/chat.md`): each runs the one command of its chat
//! (`crate::cli_chat`), opens with the chat's tab, ends once no pane shows it, and comes back as
//! that chat, never as a shell.

use std::collections::HashSet;
use std::path::Path;

use gpui_kit::Context;
use koyo_term::Source;
use koyo_term_control::Handle;

use super::Terminals;
use crate::shell::Shell;
use crate::{cli_chat, settings};

impl Terminals {
    /// A number for the terminal of a chat about to get its pane. What opens it is worked out
    /// from the pane as its view is made (`Shell::chat_source`).
    pub(crate) fn add_chat(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The terminals to close in the daemon as their panes go: those that draw a chat's CLI
    /// and that none of the panes `shown` draws any more, as a chat whose tab closed stops.
    /// Each opens again as its chat, should ⌘⇧T bring its tab back.
    pub(super) fn chats_gone(&mut self, shown: &HashSet<u64>) -> Vec<Handle> {
        let gone: Vec<(u64, Handle)> = (self.sources.iter())
            .filter(|(id, _)| !shown.contains(id))
            .filter_map(|(id, source)| match source {
                Source::Existing { handle, .. } => Some((*id, handle.clone())),
                Source::Open(_) => None,
            })
            .filter(|(_, handle)| self.draws_chat(handle))
            .collect();
        for (id, handle) in &gone {
            self.sources.remove(id);
            self.ending.insert(handle.clone());
        }
        gone.into_iter().map(|(_, handle)| handle).collect()
    }

    /// Whether the terminal called `name` in the checkout at `worktree` is one being closed
    /// that the daemon still runs: a chat reopened meanwhile waits for it to go, as opening by
    /// its name would attach to the one that's ending.
    fn still_ending(&self, name: &str, worktree: &Path) -> bool {
        self.ending.iter().any(|handle| {
            (self.states.get(handle)).is_some_and(|state| {
                state.name == name && state.worktree.as_deref() == Some(worktree)
            })
        })
    }

    /// The daemon said terminal `handle` is gone.
    pub(super) fn ended(&mut self, handle: &Handle) {
        self.ending.remove(handle);
    }

    /// Whether a pane is opening the terminal called `name`, which the daemon may run already
    /// though it hasn't said so to the pane.
    pub(super) fn opening(&self, name: &str) -> bool {
        self.sources.values().any(|source| match source {
            Source::Open(request) => request.name == name,
            Source::Existing { .. } => false,
        })
    }

    /// Whether terminal `handle` draws a chat's CLI, as the daemon says.
    pub(super) fn draws_chat(&self, handle: &Handle) -> bool {
        (self.states.get(handle)).is_some_and(|state| state.chat.is_some())
    }

    /// Terminal `id` ended or never ran: it opens again as what its pane says it is.
    pub(super) fn forget_source(&mut self, id: u64) {
        self.sources.remove(&id);
        self.views.remove(&id);
    }
}

impl Shell {
    /// Starts a chat in `provider`'s own CLI in the selected checkout, in a new tab that's
    /// shown.
    pub(crate) fn new_cli_chat(&mut self, provider: &str, cx: &mut Context<Self>) {
        let Some(worktree) = (self.workspace.branch()).map(|unit| unit.worktree.path.clone())
        else {
            return;
        };
        let id = self.terminals.add_chat();
        self.watch_terminals(cx);
        let chat = cli_chat::mint(provider);
        self.workspace.add_cli_chat_tab(&worktree, id, chat, true);
    }

    /// What opens terminal `id` when it draws a chat's CLI: the chat's one request, in the
    /// checkout its pane is on. None while the terminal the chat ran in before is still ending.
    pub(super) fn chat_source(&self, id: u64) -> Option<Source> {
        let (_, worktree, chat) = self
            .workspace
            .cli_chats()
            .find(|(drawn, ..)| *drawn == id)?;
        if (self.terminals).still_ending(&cli_chat::terminal_name(chat), worktree) {
            return None;
        }
        let koyo = std::env::current_exe().ok()?;
        let data = settings::data_dir()?;
        let request = cli_chat::request(&koyo, &data, chat, worktree);
        Some(Source::Open(Box::new(request)))
    }
}

#[cfg(test)]
mod tests;
