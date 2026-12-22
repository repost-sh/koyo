//! The terminals that draw a chat's CLI (`docs/chat.md`): each runs the one command of its chat
//! (`crate::cli_chat`), opens as the chat's pane is first shown, ends once no pane shows it, and
//! comes back as that chat, never as a shell. A chat's pane has no terminal until its daemon says
//! the one opened for it is open; should the pane go meanwhile, that terminal ends then
//! (`open.rs`).

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::{AnyElement, Context, IntoElement as _};
use koyo_agent::cli::AskParams;
use koyo_agent::ids::CliChatId;
use koyo_agent::methods::CliAsk;
use koyo_agent::session::Session;
use koyo_term_control::{CliChat, Handle, OpenRequest};

use super::Terminals;
use super::open::Awaited;
use super::states::checkout;
use crate::cli_chat;
use crate::model::{Pane, TermRef};
use crate::place::HostId;
use crate::shell::Shared;

/// What a chat was asked as it was opened, on its way to the host that starts its CLI.
pub(super) enum FirstMessage {
    /// Not told yet: the host is told once the app has reached it.
    Waiting(String),
    /// Told, and the host hasn't said it heard.
    Telling,
}

impl Terminals {
    /// The chat `chat`, about to open, was asked `text` as it was opened.
    pub(crate) fn ask(&mut self, chat: &str, text: String) {
        self.asked
            .insert(chat.to_owned(), FirstMessage::Waiting(text));
    }

    /// The terminals to close in their daemons as their panes go: those the chats' panes drew
    /// when last looked at that none of them draws now, `drawn`, and that draw a chat's CLI as
    /// their daemons say, as a chat whose tab closed stops. Each opens again as its chat, should
    /// ⌘⇧T bring its tab back.
    pub(super) fn chats_gone(&mut self, drawn: HashSet<TermRef>) -> Vec<TermRef> {
        let gone: Vec<TermRef> = (self.chats.iter())
            .filter(|terminal| !drawn.contains(*terminal))
            .filter(|terminal| self.draws_chat(terminal.host, &terminal.handle))
            .cloned()
            .collect();
        self.mark_ending(&gone);
        self.chats = drawn;
        gone
    }

    /// Whether `host`'s terminal of the chat `chat` in the checkout at `worktree` is one being
    /// closed that its daemon still runs: a chat reopened meanwhile waits for it to go, as
    /// opening the chat would find the one that's ending.
    fn still_ending(&self, host: HostId, chat: &CliChat, worktree: &Path) -> bool {
        let Some(of) = self.of(&host) else {
            return false;
        };
        of.ending.iter().any(|handle| {
            (of.states.get(handle)).is_some_and(|state| {
                state.chat.as_ref() == Some(chat) && checkout(state) == Some(worktree)
            })
        })
    }

    /// `terminals` are being closed in their daemons, until each says it's gone (`ended`).
    pub(super) fn mark_ending(&mut self, terminals: &[TermRef]) {
        for TermRef { host, handle } in terminals {
            self.of_mut(*host).ending.insert(handle.clone());
        }
    }

    /// `host`'s daemon said terminal `handle` is gone.
    pub(super) fn ended(&mut self, host: HostId, handle: &Handle) {
        self.of_mut(host).ending.remove(handle);
    }

    /// Whether a pane is having `host`'s terminal of the chat `chat` opened, which its daemon may
    /// run already though it hasn't said so.
    pub(super) fn opening(&self, host: HostId, chat: &CliChat) -> bool {
        self.opening
            .contains_key(&Awaited::Chat(host, chat.id.clone()))
    }

    /// Whether `host`'s terminal `handle` draws a chat's CLI, as its daemon says.
    pub(super) fn draws_chat(&self, host: HostId, handle: &Handle) -> bool {
        (self.state(&host, handle)).is_some_and(|state| state.chat.is_some())
    }
}

impl Shared {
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
        self.watch_terminals(HostId::This, cx);
        Pane::of_cli_chat(cli_chat::mint(provider), None)
    }

    /// Tells the agent host of `client`, the host of chat `chat`, what the chat was asked as it
    /// was opened, which its CLI then starts with. Whether the host is yet to say it heard: the
    /// terminal opens after, as its command asks the host how to start. A host that can't be told
    /// holds nothing up: the chat opens without the message, and its command says the host can't
    /// be reached.
    fn tell_first_message(
        &mut self,
        (client, chat): (Option<Arc<Session>>, CliChatId),
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match self.terminals.asked.get(&chat.0) {
            None => return false,
            Some(FirstMessage::Telling) => return true,
            Some(FirstMessage::Waiting(text)) => text.clone(),
        };
        let Some(client) = client else {
            log::warn!("no agent host to tell what a chat was asked");
            self.terminals.asked.remove(&chat.0);
            return false;
        };
        let id = chat.0.clone();
        let told = client.ordered::<CliAsk>(AskParams { chat, text });
        self.terminals.asked.insert(id.clone(), FirstMessage::Telling);
        cx.spawn(async move |this, cx| {
            if let Err(error) = told.await {
                log::warn!("telling the host what a chat was asked: {error}");
            }
            (this.update(cx, |this, cx| {
                this.terminals.asked.remove(&id);
                cx.notify();
            }))
            .ok();
        })
        .detach();
        true
    }

    /// What the pane of a chat's CLI shows once its terminal's view is made: the CLI alone.
    /// The bar over a terminal's pane says who holds a terminal of the checkout's and stops
    /// it, and its activity opens beside it; a chat's terminal is its CLI's own, which the
    /// chat's tab speaks for and closing the tab stops.
    pub(crate) fn cli_chat_content(&self, terminal: &TermRef) -> Option<AnyElement> {
        let view = self.terminals.views.get(terminal)?.responsive.clone();
        Some(view.into_any_element())
    }

    /// Opens the CLI of the chat `chat` for its pane, which has no terminal yet, as the pane is
    /// shown: the chat's one request, on the host and in the checkout its pane is on, whose agent
    /// host keeps the chat's conversation, the host it moved to with its worktree too
    /// (`docs/hosts.md` 4.1). Nothing yet while its worktree moves, as its chats start nothing
    /// then: it starts where the worktree arrives, or where it is should the move end there.
    /// Nothing yet while the terminal the chat ran in before is still ending, while the app is
    /// reaching the host's agent host, which the chat's command asks how to start its CLI: the
    /// host has the person's settings once the app has reached it; and while the host is told
    /// what the chat was asked as it was opened (`tell_first_message`). A host that can't be
    /// reached holds nothing up: the command says so in the chat's terminal.
    pub(crate) fn open_chat_terminal(&mut self, chat: &CliChat, cx: &mut Context<Self>) {
        if let Some((host, request)) = self.chat_opening(chat, cx) {
            self.open_for(Awaited::Chat(host, chat.id.clone()), (host, request), cx);
        }
    }

    /// What opens the CLI of the chat `chat` for its pane, which has no terminal yet, and on which
    /// host, as [`Shared::open_chat_terminal`] says: none while it's to wait, or while one is
    /// being opened for it already.
    pub(super) fn chat_opening(
        &mut self,
        chat: &CliChat,
        cx: &mut Context<Self>,
    ) -> Option<(HostId, OpenRequest)> {
        let (unit, _) = (self.workspace.cli_chats())
            .find(|(_, pane)| pane.chat == *chat && pane.terminal.is_none())?;
        if unit.is_moving() {
            return None;
        }
        let (host, worktree) = (unit.host, unit.worktree.path.clone());
        if self.terminals.opening(host, chat) {
            return None;
        }
        let chats = self.chat_tabs.of(&host)?.clone();
        let reaching = chats.update(cx, |chats, cx| {
            chats.connect(cx);
            chats.reaching()
        });
        if reaching || (self.terminals).still_ending(host, chat, &worktree) {
            return None;
        }
        let client = chats.read(cx).client();
        if self.tell_first_message((client, CliChatId(chat.id.clone())), cx) {
            return None;
        }
        Some((host, cli_chat::request(chat, &worktree)))
    }
}

#[cfg(test)]
mod tests;
