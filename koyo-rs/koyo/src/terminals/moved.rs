//! Terminal tabs as their checkout moves to another host (`docs/hosts.md` H2, 4.1, 4.3): a
//! terminal is a process and ends where it is, as the move stops it, but its tab stays, and gets
//! a new terminal on the host the checkout arrives on, in its folder there, called what that
//! host's daemon calls it. A shell's tab gets a new shell; a chat's in its provider's own CLI
//! gets the chat again, whose new CLI resumes the conversation that went with the worktree
//! (5.1), as it does after its CLI exited.
//! A shell's tab whose terminal ended as its checkout moved, and whose move ended where it was,
//! closes, as its terminal did; a chat's starts its CLI again where it is, its chat kept there.

use std::collections::{HashMap, HashSet};

use gpui_kit::Context;

use super::Terminals;
use crate::model::{TermRef, Workspace};
use crate::shell::Shared;

/// What following the terminal tabs' checkouts did.
#[derive(Default)]
pub(super) struct Moved {
    /// How many tabs' views it let go of, each to be made again with a new terminal.
    pub(super) reopened: usize,
    /// The shells' tabs whose terminals ended as their checkout moved, the move over where it
    /// was.
    pub(super) left: Vec<TermRef>,
    /// The chats' terminals that ended as their checkout moved, whose panes open their chats
    /// again where the checkout is now.
    pub(super) chats: Vec<TermRef>,
}

impl Terminals {
    /// Follows each terminal tab's checkout: a tab whose checkout is now on another host or in
    /// another folder shows a new shell there once it's shown (`renew.rs`), or, a chat's, its
    /// chat again; a tab dragged to another checkout keeps its terminal where it is.
    pub(super) fn follow_moves(&mut self, workspace: &Workspace) -> Moved {
        let chats: HashSet<&TermRef> = (workspace.cli_chats())
            .filter_map(|(_, chat)| chat.terminal.as_ref()).collect();
        let mut moved = Moved::default();
        let mut seats = HashMap::new();
        for (unit, terminal) in workspace.terminals_held() {
            let now = (unit.id.clone(), unit.seat());
            let was = self.seats.remove(terminal);
            let chat = chats.contains(terminal);
            let arrived = was.is_some_and(|(worktree, seat)| worktree == now.0 && seat != now.1);
            let ended_here = !arrived && !unit.is_moving() && self.ended_moving.remove(terminal);
            if arrived {
                self.ended_moving.remove(terminal);
            }
            if chat && (arrived || ended_here) {
                moved.reopened += usize::from(self.views.remove(terminal).is_some());
                moved.chats.push(terminal.clone());
            } else if arrived {
                moved.reopened += usize::from(self.views.remove(terminal).is_some());
                self.respawning.remove(terminal);
                self.renewing.insert(terminal.clone());
            } else if ended_here {
                moved.left.push(terminal.clone());
            }
            seats.insert(terminal.clone(), now);
        }
        self.seats = seats;
        let seats = &self.seats;
        self.ended_moving
            .retain(|terminal| seats.contains_key(terminal));
        moved
    }
}

impl Shared {
    /// `terminal` was closed: its tab closes, but one whose checkout moves, which stays for a new
    /// terminal where the checkout arrives, and one that shows a new shell in its place.
    pub(super) fn terminal_closed(&mut self, terminal: &TermRef, cx: &mut Context<Self>) {
        let moving = (self.workspace.terminals_held())
            .any(|(unit, held)| held == terminal && unit.is_moving());
        if moving {
            self.terminals.ended_moving.insert(terminal.clone());
        } else if !self.terminals.renewing.contains(terminal) {
            self.close_terminal_tab(terminal, cx);
        }
    }
}

#[cfg(test)]
mod tests;
