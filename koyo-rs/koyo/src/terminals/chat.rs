//! The terminals that draw a chat's CLI (`docs/chat.md`): each runs the one command of its chat
//! (`crate::cli_chat`), opens with the chat's tab, ends once no pane shows it, and comes back as
//! that chat, never as a shell.

use std::collections::HashSet;
use std::path::Path;

use gpui_kit::{AnyElement, Context, IntoElement as _};
use koyo_agent::protocol::cli::AskParams;
use koyo_agent::protocol::ids::CliChatId;
use koyo_agent::protocol::methods::CliAsk;
use koyo_term::Source;
use koyo_term_control::Handle;

use super::Terminals;
use crate::model::Pane;
use crate::shell::Shared;
use crate::{cli_chat, settings};

/// What a chat was asked as it was opened, on its way to the host that starts its CLI.
pub(super) enum FirstMessage {
    /// Not told yet: the host is told once the app has reached it.
    Waiting(String),
    /// Told, and the host hasn't said it heard.
    Telling,
}

impl Terminals {
    /// A number for the terminal of a chat about to get its pane. What opens it is worked out
    /// from the pane as its view is made (`Shared::chat_source`).
    pub(crate) fn add_chat(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The chat of terminal `id`, about to open, was asked `text` as it was opened.
    pub(crate) fn ask(&mut self, id: u64, text: String) {
        self.asked.insert(id, FirstMessage::Waiting(text));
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
        self.asked.remove(&id);
        self.sources.remove(&id);
        self.views.remove(&id);
    }
}

impl Shared {
    /// A pane for a new chat in `provider`'s own CLI, which starts in the checkout the pane
    /// is put on once it's shown.
    pub(crate) fn cli_chat_pane(&mut self, provider: &str, cx: &mut Context<Self>) -> Pane {
        let id = self.terminals.add_chat();
        self.watch_terminals(cx);
        Pane::of_cli_chat(cli_chat::mint(provider), id)
    }

    /// Tells the host what the chat of terminal `id` was asked as it was opened, which its CLI
    /// then starts with. Whether the host is yet to say it heard: the terminal opens after, as
    /// its command asks the host how to start. A host that can't be told holds nothing up: the
    /// chat opens without the message, and its command says the host can't be reached.
    fn tell_first_message(&mut self, id: u64, chat: CliChatId, cx: &mut Context<Self>) -> bool {
        let text = match self.terminals.asked.get(&id) {
            None => return false,
            Some(FirstMessage::Telling) => return true,
            Some(FirstMessage::Waiting(text)) => text.clone(),
        };
        let Some(client) = self.chats().read(cx).client() else {
            log::warn!("no agent host to tell what a chat was asked");
            self.terminals.asked.remove(&id);
            return false;
        };
        let told = client.ordered::<CliAsk>(AskParams { chat, text });
        self.terminals.asked.insert(id, FirstMessage::Telling);
        cx.spawn(async move |shell, cx| {
            if let Err(error) = told.await {
                log::warn!("telling the host what a chat was asked: {error}");
            }
            (shell.update(cx, |shell, cx| {
                shell.terminals.asked.remove(&id);
                cx.notify();
            }))
            .ok();
        })
        .detach();
        true
    }

    /// What the pane of a chat's CLI shows once terminal `id`'s view is made: the CLI alone.
    /// The bar over a terminal's pane says who holds a terminal of the checkout's and stops
    /// it, and its activity opens beside it; a chat's terminal is its CLI's own, which the
    /// chat's tab speaks for and closing the tab stops.
    pub(crate) fn cli_chat_content(&self, id: u64) -> Option<AnyElement> {
        let view = self.terminals.views.get(&id)?.responsive.clone();
        Some(view.into_any_element())
    }

    /// What opens terminal `id` when it draws a chat's CLI: the chat's one request, in the
    /// checkout its pane is on. None while the terminal the chat ran in before is still ending,
    /// while the app is reaching its agent host, which the chat's command asks how to start
    /// its CLI: the host has the person's settings once the app has reached it; and while the
    /// host is told what the chat was asked as it was opened (`tell_first_message`). A host that can't be
    /// reached holds nothing up: the command says so in the chat's terminal.
    pub(super) fn chat_source(&mut self, id: u64, cx: &mut Context<Self>) -> Option<Source> {
        let reaching = self.chats().update(cx, |chats, cx| {
            chats.connect(cx);
            chats.reaching()
        });
        if reaching {
            return None;
        }
        let (worktree, pane) = (self.workspace.cli_chats()).find(|(_, chat)| chat.terminal == id)?;
        let chat = &pane.chat;
        if (self.terminals).still_ending(&cli_chat::terminal_name(chat), worktree) {
            return None;
        }
        let koyo = std::env::current_exe().ok()?;
        let data = settings::data_dir()?;
        let request = cli_chat::request(&koyo, &data, chat, worktree);
        let chat = CliChatId(chat.id.clone());
        (!self.tell_first_message(id, chat, cx)).then(|| Source::Open(Box::new(request)))
    }
}

#[cfg(test)]
mod tests;
