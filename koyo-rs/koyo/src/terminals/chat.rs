//! The terminals that draw a chat's CLI (`docs/chat.md`): each runs the one command of its chat
//! (`crate::cli_chat`), opens with the chat's tab, ends once no pane shows it, and comes back as
//! that chat, never as a shell.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::{AnyElement, Context, IntoElement as _};
use koyo_agent::agent_client::AgentClient;
use koyo_agent::protocol::cli::AskParams;
use koyo_agent::protocol::ids::CliChatId;
use koyo_agent::protocol::methods::CliAsk;
use koyo_term::Source;
use koyo_term_control::{Handle, Naming};

use super::{Shown, Terminals};
use crate::cli_chat;
use crate::model::Pane;
use crate::place::HostId;
use crate::shell::Shell;

/// What a chat was asked as it was opened, on its way to the host that starts its CLI.
pub(super) enum FirstMessage {
    /// Not told yet: the host is told once the app has reached it.
    Waiting(String),
    /// Told, and the host hasn't said it heard.
    Telling,
}

impl Terminals {
    /// A number for the terminal of a chat about to get its pane. What opens it is worked out
    /// from the pane as its view is made (`Shell::chat_source`).
    pub(crate) fn add_chat(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The chat of terminal `id`, about to open, was asked `text` as it was opened.
    pub(crate) fn ask(&mut self, id: u64, text: String) {
        self.asked.insert(id, FirstMessage::Waiting(text));
    }

    /// The terminals to close in their daemons as their panes go, by their hosts: those that
    /// draw a chat's CLI and that none of the panes `shown` draws any more, as a chat whose tab
    /// closed stops. Each opens again as its chat, should ⌘⇧T bring its tab back.
    pub(super) fn chats_gone(&mut self, shown: &HashSet<u64>) -> Vec<(HostId, Handle)> {
        let gone: Vec<(u64, HostId, Handle)> = (self.sources.keys().copied())
            .filter(|id| !shown.contains(id))
            .filter_map(|id| {
                let (host, handle) = self.terminal_of(id)?;
                Some((id, host, handle.clone()))
            })
            .filter(|(_, host, handle)| self.draws_chat(*host, handle))
            .collect();
        for (id, host, handle) in &gone {
            self.sources.remove(id);
            self.of_mut(*host).ending.insert(handle.clone());
        }
        gone.into_iter().map(|(_, host, handle)| (host, handle)).collect()
    }

    /// Whether `host`'s terminal called `name` in the checkout at `worktree` is one being
    /// closed that its daemon still runs: a chat reopened meanwhile waits for it to go, as
    /// opening by its name would attach to the one that's ending.
    fn still_ending(&self, host: HostId, name: &str, worktree: &Path) -> bool {
        let Some(of) = self.of(&host) else {
            return false;
        };
        of.ending.iter().any(|handle| {
            (of.states.get(handle)).is_some_and(|state| {
                state.name == name && state.worktree.as_deref() == Some(worktree)
            })
        })
    }

    /// `host`'s daemon said terminal `handle` is gone.
    pub(super) fn ended(&mut self, host: HostId, handle: &Handle) {
        self.of_mut(host).ending.remove(handle);
    }

    /// Whether a pane is opening `host`'s terminal called `name`, which its daemon may run
    /// already though it hasn't said so to the pane.
    pub(super) fn opening(&self, host: HostId, name: &str) -> bool {
        self.sources.values().any(|shown| match &shown.source {
            Source::Open(request) if shown.host == host => {
                matches!(&request.name, Naming::Exactly(opening) if opening == name)
            }
            Source::Open(_) | Source::Existing { .. } => false,
        })
    }

    /// Whether `host`'s terminal `handle` draws a chat's CLI, as its daemon says.
    pub(super) fn draws_chat(&self, host: HostId, handle: &Handle) -> bool {
        (self.state(&host, handle)).is_some_and(|state| state.chat.is_some())
    }

    /// Terminal `id` ended or never ran: it opens again as what its pane says it is.
    pub(super) fn forget_source(&mut self, id: u64) {
        self.asked.remove(&id);
        self.sources.remove(&id);
        self.views.remove(&id);
        self.unconfirmed.remove(&id);
    }
}

impl Shell {
    /// Has the host each chat in a CLI runs on forget those the window let go of, no pane
    /// showing one and no closed tab holding it, once the host's list of terminals, caught up on
    /// a live connection, has no terminal of it (`docs/remote.md` 6.3). Another device's closed
    /// tabs aren't asked: closing a chat closes it everywhere.
    pub(crate) fn forget_cli_chats_gone(&mut self, cx: &mut Context<Self>) {
        let held = (self.workspace.cli_chats_held())
            .map(|(chat, host)| (chat.to_owned(), host))
            .collect();
        let letting_go = self.chat_tabs.hold_cli_chats(held);
        let gone: Vec<(HostId, String)> = (letting_go.into_iter())
            .filter(|(host, chat)| {
                (self.terminals.states(host))
                    .filter(|states| states.caught_up())
                    .is_some_and(|states| !states.has_chat(chat))
            })
            .collect();
        if !gone.is_empty() {
            self.chat_tabs.forget_cli(&gone, cx);
        }
    }

    /// A pane for a new chat in `provider`'s own CLI, which starts in the checkout the pane
    /// is put on once it's shown.
    pub(crate) fn cli_chat_pane(&mut self, provider: &str, cx: &mut Context<Self>) -> Pane {
        let id = self.terminals.add_chat();
        self.watch_terminals(HostId::This, cx);
        Pane::of_cli_chat(cli_chat::mint(provider), id)
    }

    /// Tells the agent host of `client`, the host of chat `chat` that terminal `id` draws, what
    /// the chat was asked as it was opened, which its CLI then starts with. Whether the host is
    /// yet to say it heard: the terminal opens after, as its command asks the host how to
    /// start. A host that can't be told holds nothing up: the chat opens without the message,
    /// and its command says the host can't be reached.
    fn tell_first_message(
        &mut self,
        id: u64,
        (client, chat): (Option<Arc<AgentClient>>, CliChatId),
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match self.terminals.asked.get(&id) {
            None => return false,
            Some(FirstMessage::Telling) => return true,
            Some(FirstMessage::Waiting(text)) => text.clone(),
        };
        let Some(client) = client else {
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

    /// What opens terminal `id` when it draws a chat's CLI: the chat's one request, on the host
    /// and in the checkout its pane is on, whose agent host keeps the chat's conversation, the
    /// host it moved to with its worktree too (`docs/hosts.md` 4.1). None while its worktree
    /// moves, as its chats start nothing then: it starts where the worktree arrives, or where
    /// it is should the move end there. None while the terminal the chat ran in before is still
    /// ending, while the app is reaching the host's agent host, which the chat's command asks how
    /// to start its CLI: the host has the person's settings once the app has reached it; and
    /// while the host is told what the chat was asked as it was opened (`tell_first_message`). A
    /// host that can't be reached holds nothing up: the command says so in the chat's terminal.
    pub(super) fn chat_source(&mut self, id: u64, cx: &mut Context<Self>) -> Option<Shown> {
        let (unit, pane) = (self.workspace.cli_chats()).find(|(_, chat)| chat.terminal == id)?;
        if unit.is_moving() {
            return None;
        }
        let (host, worktree, chat) = (unit.host, unit.worktree.path.clone(), pane.chat.clone());
        let chats = self.chat_tabs.of(&host)?.clone();
        let reaching = chats.update(cx, |chats, cx| {
            chats.connect(cx);
            chats.reaching()
        });
        if reaching {
            return None;
        }
        if (self.terminals).still_ending(host, &cli_chat::terminal_name(&chat), &worktree) {
            return None;
        }
        let source = Source::Open(Box::new(cli_chat::request(&chat, &worktree)));
        let client = chats.read(cx).client();
        let told = self.tell_first_message(id, (client, CliChatId(chat.id)), cx);
        (!told).then_some(Shown { host, source })
    }
}

#[cfg(test)]
mod tests;
