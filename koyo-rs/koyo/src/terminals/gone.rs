//! Letting go of the terminals whose panes are gone (`docs/terminals.md`): their views, which
//! detaches them, and, for a chat's CLI, the terminal itself in the daemon.

use std::collections::HashSet;

use gpui_kit::{Context, Focusable as _};
use koyo_term_control::Handle;

use super::Terminals;
use super::moved::Moved;
use crate::model::Workspace;
use crate::place::HostId;
use crate::shell::Shell;

/// What `Terminals::retain` let go of.
pub(super) struct LetGo {
    /// How many things it let go of.
    pub(super) count: usize,
    /// The terminals of the chats whose tabs closed, by their hosts, to close in their daemons.
    pub(super) ended: Vec<(HostId, Handle)>,
}

impl Terminals {
    /// Lets go of the views whose panes closed, which detaches them, and says what it let go
    /// of. A closed tab's terminals stay known, so ⌘⇧T opens them again; a chat's CLI ends
    /// with its tab.
    pub(super) fn retain(&mut self, workspace: &Workspace) -> LetGo {
        let shown: HashSet<u64> = workspace.terminal_tabs().map(|(_, id)| id).collect();
        let ended = self.chats_gone(&shown);
        let known: HashSet<u64> = (shown.iter().copied())
            .chain(workspace.closed_terminals())
            .collect();
        let held = self.held();
        self.views.retain(|id, _| shown.contains(id));
        self.unconfirmed.retain(|id| shown.contains(id));
        self.panels.retain(|id, _| shown.contains(id));
        self.typing.retain(|id, _| shown.contains(id));
        self.sources.retain(|id, _| known.contains(id));
        LetGo {
            count: held - self.held(),
            ended,
        }
    }

    fn held(&self) -> usize {
        self.views.len()
            + self.unconfirmed.len()
            + self.panels.len()
            + self.typing.len()
            + self.sources.len()
    }
}

impl Shell {
    /// Takes terminal `id`'s tab away, as its daemon said it closed: with the keyboard in its
    /// view, what shows in its place has it.
    pub(super) fn close_terminal_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(view) = self.terminals.view(id) {
            self.keys_from_gone(view.focus_handle(cx));
        }
        self.workspace.close_terminal_pane(id);
        self.let_go_of_terminals_gone(cx);
        cx.notify();
    }

    /// Follows the terminal tabs' checkouts as they move (`moved.rs`), lets go of the terminal
    /// views of the panes gone, closes the terminals of the chats among them, and says how many
    /// things it let go of.
    pub(crate) fn let_go_of_terminals_gone(&mut self, cx: &mut Context<Self>) -> usize {
        let Moved { reopened, left } = self.terminals.follow_moves(&self.workspace);
        for id in left {
            self.workspace.close_terminal_pane(id);
        }
        let LetGo { count, ended } = self.terminals.retain(&self.workspace);
        self.close_on_hosts(ended, cx);
        self.forget_cli_chats_gone(cx);
        count + reopened
    }
}
