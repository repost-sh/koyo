//! Panes whose terminals ended for good and show a new shell in their place (`docs/terminals.md`
//! 7.1): a tab's the person closed, which closing ended, should ⌘⇧T bring it back; and a tab's
//! whose checkout moved to another host, as the move ended it (`moved.rs`). The pane keeps the
//! terminal that ended until the new one is open, in the checkout it's on then, closed as
//! Settings → Terminal says; then it shows that one, called what its daemon calls it.

use gpui_kit::Context;
use koyo_term_control::{CloseAfterExit, OpenRequest, Program};

use super::Terminals;
use super::open::{Awaited, opening};
use crate::model::{TermRef, Workspace};
use crate::place::HostId;
use crate::settings;
use crate::shell::Shared;

impl Terminals {
    /// Whether `terminal` ended for good, its pane to show a new shell in its place.
    pub(crate) fn renews(&self, terminal: &TermRef) -> bool {
        self.renewing.contains(terminal)
    }
}

impl Shared {
    /// Closes `terminals` in their daemons as their tab or pane closes, so they don't come back.
    /// Their panes, should ⌘⇧T bring them back, show a new shell each.
    pub(crate) fn end_terminals(&mut self, terminals: &[TermRef], cx: &mut Context<Self>) {
        let ending: Vec<TermRef> = (self.workspace.terminals_held())
            .map(|(_, held)| held)
            .filter(|held| terminals.contains(held) && !self.terminals.renewing.contains(*held))
            .cloned()
            .collect();
        for terminal in &ending {
            self.terminals.respawning.remove(terminal);
            self.terminals.renewing.insert(terminal.clone());
        }
        self.close_on_hosts(ending, cx);
    }

    /// Opens a new shell for each pane shown among `was`, whose terminals ended for good: each
    /// shows its new one once it's open (`open.rs`).
    pub(crate) fn renew_terminals(&mut self, was: Vec<TermRef>, cx: &mut Context<Self>) {
        let close_after_exit = settings::get(cx).terminal_clean_up.close_after_exit();
        for terminal in was {
            if let Some(opening) = renewal(&self.workspace, &terminal, close_after_exit) {
                self.open_for(Awaited::Renewal(terminal), opening, cx);
            }
        }
    }
}

/// What opens the new shell of the pane that showed `was`, and on which host: in the checkout
/// the pane is on now, closed `close_after_exit` once it ends. None when no pane open shows it.
pub(super) fn renewal(
    workspace: &Workspace,
    was: &TermRef,
    close_after_exit: CloseAfterExit,
) -> Option<(HostId, OpenRequest)> {
    let (unit, _) = workspace.terminals_held().find(|(_, held)| *held == was)?;
    let request = opening(&unit.worktree.path, Program::Shell, close_after_exit);
    Some((unit.host, request))
}
