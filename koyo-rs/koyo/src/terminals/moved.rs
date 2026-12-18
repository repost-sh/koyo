//! Terminal tabs as their checkout moves to another host (`docs/hosts.md` H2, 4.1, 4.3): a
//! terminal is a process and ends where it is, as the move stops it, but its tab stays, and gets
//! a new terminal on the host the checkout arrives on, in its folder there. A shell's tab gets a
//! new shell, of its name when it was given the name, else named after the shell there, as its
//! name was made from the one it left; a chat's in its provider's own CLI gets the chat again,
//! whose new CLI resumes the conversation that went with the worktree (5.1), as it does after
//! its CLI exited.
//! A shell's tab whose terminal ended as its checkout moved, and whose move ended where it was,
//! closes, as its terminal did; a chat's starts its CLI again where it is, its chat kept there.

use std::collections::{HashMap, HashSet};

use gpui_kit::Context;
use koyo_term::Source;
use koyo_term_control::{OpenRequest, Place, Selector};

use super::{Shown, Terminals, new_shell};
use crate::model::Workspace;
use crate::place::Seat;
use crate::shell::Shared;

/// What following the terminal tabs' checkouts did.
#[derive(Default)]
pub(super) struct Moved {
    /// How many tabs' views it let go of, each to be made again with a new terminal.
    pub(super) reopened: usize,
    /// The shells' tabs whose terminals ended as their checkout moved, the move over where it
    /// was.
    pub(super) left: Vec<u64>,
}

impl Terminals {
    /// Follows each terminal tab's checkout: a tab whose checkout is now on another host or in
    /// another folder, by its id, opens a new terminal there; a tab dragged to another checkout
    /// keeps its terminal where it is.
    pub(super) fn follow_moves(&mut self, workspace: &Workspace) -> Moved {
        let chats: HashSet<u64> = workspace.cli_chats().map(|(_, chat)| chat.terminal).collect();
        let mut moved = Moved::default();
        let mut seats = HashMap::new();
        for (unit, id) in workspace.terminal_tabs() {
            let now = (unit.id.clone(), unit.seat());
            let was = self.seats.remove(&id);
            let chat = chats.contains(&id);
            let arrived = was.is_some_and(|(worktree, seat)| worktree == now.0 && seat != now.1);
            let ended_here = !arrived && !unit.is_moving() && self.ended_moving.remove(&id);
            if arrived {
                self.ended_moving.remove(&id);
            }
            if chat && (arrived || ended_here) {
                moved.reopened += usize::from(self.start_chat_again(id));
            } else if arrived {
                moved.reopened += usize::from(self.reopen(id, &now.1));
            } else if ended_here {
                moved.left.push(id);
            }
            seats.insert(id, now);
        }
        self.seats = seats;
        let seats = &self.seats;
        self.ended_moving.retain(|id| seats.contains_key(id));
        moved
    }

    /// Has terminal tab `id` open a new shell at `seat`, called as its terminal was when it was
    /// given the name, else after the shell there (`new_shell`), its view made again: whether it
    /// had one to let go of.
    fn reopen(&mut self, id: u64, seat: &Seat) -> bool {
        let Some(shown) = self.sources.get(&id) else {
            return false;
        };
        let request = match &shown.source {
            Source::Existing {
                name, name_from, ..
            } => new_shell(&seat.path, name.clone(), *name_from),
            Source::Open(request) => OpenRequest {
                place: Place::worktree(Selector::Path(seat.path.clone())),
                ..(**request).clone()
            },
        };
        let source = Source::Open(Box::new(request));
        self.sources.insert(id, Shown { host: seat.host, source });
        self.views.remove(&id).is_some()
    }

    /// Has the chat that terminal `id` draws open again as its view is next made, on its
    /// checkout's host and in its folder there (`Shared::chat_source`): whether it had a view to
    /// let go of.
    fn start_chat_again(&mut self, id: u64) -> bool {
        self.sources.remove(&id);
        self.unconfirmed.remove(&id);
        self.views.remove(&id).is_some()
    }
}

impl Shared {
    /// Terminal tab `id`'s terminal was closed: its tab closes, but one whose checkout moves,
    /// which stays for a new terminal where the checkout arrives.
    pub(super) fn terminal_closed(&mut self, id: u64, cx: &mut Context<Self>) {
        let moving =
            (self.workspace.terminal_tabs()).any(|(unit, tab)| tab == id && unit.is_moving());
        if moving {
            self.terminals.ended_moving.insert(id);
        } else {
            self.close_terminal_tab(id, cx);
        }
    }
}

#[cfg(test)]
mod tests;
