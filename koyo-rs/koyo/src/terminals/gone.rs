//! Letting go of the terminals whose panes are gone (`docs/terminals.md`): their views, which
//! detaches them, and, for a chat's CLI, the terminal itself in the daemon. A terminal whose
//! pane closed and was kept to bring back runs on while its close is kept, and ends in the
//! daemon once its close is let go, past the 25 kept or with its checkout gone.

use std::collections::HashSet;

use gpui_kit::{Context, Focusable as _};
use koyo_term_control::Handle;

use super::Terminals;
use super::moved::Moved;
use crate::model::{Spot, Win, Workspace};
use crate::place::HostId;
use crate::shell::Shared;

/// What `Terminals::retain` let go of.
pub(super) struct LetGo {
    /// How many things it let go of.
    pub(super) count: usize,
    /// The terminals of the chats whose tabs closed, and of the closes let go, by their hosts,
    /// to close in their daemons.
    pub(super) ended: Vec<(HostId, Handle)>,
}

impl Terminals {
    /// Lets go of the views whose panes closed, which detaches them, and says what it let go
    /// of. A closed tab's terminals stay known while its close is kept, so ⌘⇧T opens them
    /// again, and end once it's let go; a chat's CLI ends with its tab.
    pub(super) fn retain(&mut self, workspace: &Workspace) -> LetGo {
        let shown: HashSet<u64> = workspace.terminal_tabs().map(|(_, id)| id).collect();
        let kept: HashSet<u64> = workspace.closed_terminals().collect();
        let mut ended = self.chats_gone(&shown);
        ended.extend(self.let_go_with_their_closes(&shown, &kept));
        let known: HashSet<u64> = shown.union(&kept).copied().collect();
        self.kept = kept;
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

    /// The terminals of the closes kept when last looked at, and neither shown nor kept now,
    /// marked ending: their closes were let go.
    fn let_go_with_their_closes(
        &mut self,
        shown: &HashSet<u64>,
        kept: &HashSet<u64>,
    ) -> Vec<(HostId, Handle)> {
        let gone: Vec<(HostId, Handle)> = (self.kept.iter())
            .filter(|id| !shown.contains(id) && !kept.contains(id))
            .filter_map(|id| self.terminal_of(*id).map(|(host, handle)| (host, handle.clone())))
            .collect();
        for (host, handle) in &gone {
            self.of_mut(*host).ending.insert(handle.clone());
        }
        gone
    }

    fn held(&self) -> usize {
        self.views.len()
            + self.unconfirmed.len()
            + self.panels.len()
            + self.typing.len()
            + self.sources.len()
    }
}

impl Shared {
    /// Takes terminal `id`'s tab away, as its daemon said it closed: with the keyboard in its
    /// view, what shows in its place has it.
    pub(super) fn close_terminal_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        self.keys_from_closing(id, cx);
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

    /// Has the window holding terminal tab `id`, about to go, note where its view took the
    /// keyboard, a moment from now: the window's next frame hands it to what shows in its place
    /// (`Shell::keys_from_gone`).
    fn keys_from_closing(&self, id: u64, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.view(id) else {
            return;
        };
        let found = (self.workspace).find_pane(|pane| pane.terminal() == Some(id));
        let win = found.map_or(Win::Main, |((project, branch, tab), _)| {
            self.workspace
                .holder_of(Spot::Checkout(project, branch, tab))
        });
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
    use koyo_term::Source;
    use koyo_term_control::{Handle, NameFrom};

    use crate::model::{KEPT, NewPane};
    use crate::place::HostId;
    use crate::test_support::{repo, select, shell_with};

    #[gpui_kit::test]
    fn a_terminal_kept_with_its_close_ends_once_the_close_is_let_go(cx: &mut TestAppContext) {
        let root = repo("terminal-kept-close", &[("README.md", "hi\n")]);
        let (_, shell) = shell_with(&[&root], cx);
        select(&shell, &root, cx);
        let ended = shell.update(cx, |shell, cx| {
            let by = shell.win;
            let kept = shell.shared.update(cx, |shared, cx| {
                let source = Source::Existing {
                    handle: Handle("term_kept".into()),
                    name: "zsh".into(),
                    name_from: NameFrom::Given,
                };
                let id = shared.terminals.add(HostId::This, source);
                let seat = shared.workspace.branch(by).unwrap().seat();
                (shared.workspace).add_terminal_tab(&seat, id, "zsh".into(), true);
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
        assert_eq!(let_go, [(HostId::This, Handle("term_kept".into()))]);
    }
}
