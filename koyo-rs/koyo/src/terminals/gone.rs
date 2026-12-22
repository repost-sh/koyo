//! Letting go of the terminals whose panes are gone (`docs/terminals.md`): their views, which
//! detaches them, and, for a chat's CLI, the terminal itself in the daemon. A terminal whose
//! pane closed and was kept to bring back runs on while its close is kept, and ends in the
//! daemon once its close is let go, past the 25 kept or with its checkout gone.

use std::collections::HashSet;

use gpui_kit::{Context, Focusable as _};

use super::Terminals;
use super::moved::Moved;
use super::open::Awaited;
use crate::model::{TermRef, Workspace};
use crate::place::HostId;
use crate::shell::Shared;

/// What `Terminals::retain` let go of.
pub(super) struct LetGo {
    /// How many things it let go of.
    pub(super) count: usize,
    /// The terminals of the chats whose tabs closed, and of the closes let go, to close in their
    /// daemons.
    pub(super) ended: Vec<TermRef>,
}

impl Terminals {
    /// Lets go of the views whose panes closed, which detaches them, and says what it let go
    /// of. A closed tab's terminals stay known while its close is kept, so ⌘⇧T opens them
    /// again, and end once it's let go; a chat's CLI ends with its tab.
    pub(super) fn retain(&mut self, workspace: &Workspace) -> LetGo {
        let shown: HashSet<TermRef> = workspace
            .terminals_held()
            .map(|(_, terminal)| terminal.clone())
            .collect();
        let kept: HashSet<TermRef> = workspace.closed_terminals().cloned().collect();
        let drawing = (workspace.cli_chats()).filter_map(|(_, chat)| chat.terminal.clone());
        let mut ended = self.chats_gone(drawing.collect());
        ended.extend(self.let_go_with_their_closes(&shown, &kept));
        let known: HashSet<&TermRef> = shown.union(&kept).collect();
        let held = self.held();
        self.views.retain(|terminal, _| shown.contains(terminal));
        self.unconfirmed.retain(|terminal| shown.contains(terminal));
        self.panels.retain(|terminal, _| shown.contains(terminal));
        self.respawning.retain(|terminal| known.contains(terminal));
        self.renewing.retain(|terminal| known.contains(terminal));
        let chats: HashSet<(HostId, &str)> = (workspace.cli_chats())
            .map(|(unit, pane)| (unit.host, pane.chat.id.as_str()))
            .collect();
        self.opening.retain(|awaited, _| match awaited {
            Awaited::Renewal(was) => shown.contains(was),
            Awaited::Chat(host, chat) => chats.contains(&(*host, chat.as_str())),
        });
        self.kept = kept;
        LetGo {
            count: held - self.held(),
            ended,
        }
    }

    /// The terminals of the closes kept when last looked at, and neither shown nor kept now,
    /// marked ending: their closes were let go. Not one that ended already, which its pane
    /// was to show a new shell in place of.
    fn let_go_with_their_closes(
        &mut self,
        shown: &HashSet<TermRef>,
        kept: &HashSet<TermRef>,
    ) -> Vec<TermRef> {
        let gone: Vec<TermRef> = (self.kept.iter())
            .filter(|terminal| !shown.contains(*terminal) && !kept.contains(*terminal))
            .filter(|terminal| !self.renewing.contains(*terminal))
            .cloned()
            .collect();
        self.mark_ending(&gone);
        gone
    }

    fn held(&self) -> usize {
        self.views.len()
            + self.unconfirmed.len()
            + self.panels.len()
            + self.respawning.len()
            + self.renewing.len()
            + self.opening.len()
    }
}

impl Shared {
    /// Takes `terminal`'s tab away, as its daemon said it closed: with the keyboard in its view,
    /// what shows in its place has it.
    pub(super) fn close_terminal_tab(&mut self, terminal: &TermRef, cx: &mut Context<Self>) {
        self.keys_from_closing(terminal, cx);
        self.workspace.let_go_terminal(terminal);
        self.let_go_of_terminals_gone(cx);
        cx.notify();
    }

    /// Follows the terminal tabs' checkouts as they move (`moved.rs`), lets go of the terminal
    /// views of the panes gone, closes the terminals of the chats among them, and says how many
    /// things it let go of.
    pub(crate) fn let_go_of_terminals_gone(&mut self, cx: &mut Context<Self>) -> usize {
        let Moved {
            reopened,
            left,
            chats,
        } = self.terminals.follow_moves(&self.workspace);
        for terminal in &left {
            self.workspace.let_go_terminal(terminal);
        }
        for terminal in &chats {
            self.workspace.forget_cli_chat_terminal(terminal);
        }
        let LetGo { count, ended } = self.terminals.retain(&self.workspace);
        self.close_on_hosts(ended, cx);
        self.forget_cli_chats_gone(cx);
        count + reopened
    }

    /// Has the window holding `terminal`'s tab, about to go, note where its view took the
    /// keyboard, a moment from now: the window's next frame hands it to what shows in its place
    /// (`Shell::keys_from_gone`).
    fn keys_from_closing(&self, terminal: &TermRef, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.view(terminal) else {
            return;
        };
        let win = self.workspace.holder_of_pane(|pane| pane.holds_terminal(terminal));
        let Some((_, shell)) = self.window(win) else {
            return;
        };
        let keys = view.focus_handle(cx);
        cx.defer(move |cx| {
            let _ = shell.update(cx, |shell, _| shell.keys_from_gone(keys));
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use koyo_term_control::Handle;

    use crate::model::{Grouped, KEPT, NewPane, TermRef};
    use crate::place::HostId;
    use crate::test_support::{repo, select, shell_with};

    #[gpui_kit::test]
    fn a_terminal_kept_with_its_close_ends_once_the_close_is_let_go(cx: &mut TestAppContext) {
        let root = repo("terminal-kept-close", &[("README.md", "hi\n")]);
        let (_, shell) = shell_with(&[&root], cx);
        select(&shell, &root, cx);
        let terminal = TermRef {
            host: HostId::This,
            handle: Handle("term_kept".into()),
        };
        let ended = shell.update(cx, |shell, cx| {
            let by = shell.win;
            let kept = shell.shared.update(cx, |shared, cx| {
                let seat = shared.workspace.branch(by).unwrap().seat();
                let grouped = Grouped {
                    terminal: terminal.clone(),
                    title: "zsh".into(),
                };
                (shared.workspace).add_terminal(&seat, grouped, true);
                let at = shared.workspace.shown_tab(by).unwrap();
                shared.close_tab_now(at, cx);
                shared.terminals.retain(&shared.workspace).ended
            });
            for _ in 0..KEPT {
                shell.new_tab(NewPane::Launcher, cx);
                shell.shared.update(cx, |shared, cx| {
                    let at = shared.workspace.shown_tab(by).unwrap();
                    shared.close_tab_now(at, cx);
                });
            }
            let let_go = (shell.shared).update(cx, |shared, _| {
                shared.terminals.retain(&shared.workspace).ended
            });
            (kept, let_go)
        });
        let (kept, let_go) = ended;
        assert_eq!(kept, [], "it runs on while Undo can bring it back");
        assert_eq!(let_go, [terminal]);
    }
}
