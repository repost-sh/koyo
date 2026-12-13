//! Terminals opened in tabs: a shell, named after the host's shell and the next free number,
//! or a program under a name of the caller's choosing, by the daemon of the checkout's host; and
//! a terminal this machine's daemon runs already, shown where its tab is or in a new tab of its
//! checkout. The request says what is wanted, and the host names the terminal and builds what it
//! runs (`docs/remote.md` 6.5).

use std::path::Path;

use gpui_kit::{Context, Entity};
use koyo_term::{Source, TerminalView};
use koyo_term_control::{Handle, Naming, OpenRequest, Place, Program, Selector, terminal};

use super::Terminals;
use crate::model::BranchUnit;
use crate::place::{HostId, Seat};
use crate::settings::ProjectScript;
use crate::shell::Shell;

/// What a tab opening a terminal is called until the daemon names the terminal.
fn tab_title(name: &Naming) -> String {
    match name {
        Naming::Exactly(name) | Naming::After(name) => name.clone(),
        Naming::Shell => "Terminal".to_owned(),
    }
}

impl Terminals {
    /// The view of terminal tab `id`, once it's made.
    pub fn view(&self, id: u64) -> Option<Entity<TerminalView>> {
        self.views.get(&id).map(|made| made.view.clone())
    }

    /// The terminal tab `id` shows, by its daemon handle, once it's known.
    pub fn handle(&self, id: u64) -> Option<&Handle> {
        self.handle_of(id)
    }

    /// How many terminals of `host`'s checkout at `worktree` its daemon counts against the
    /// worktree's `HELD_TERMINALS`, as it has said.
    pub(crate) fn held_in(&self, host: &HostId, worktree: &Path) -> usize {
        (self.states(host)).map_or(0, |states| states.held_in(worktree))
    }

    /// How many terminals this machine's daemon has said run in its checkout at `worktree`, its
    /// chats' aside.
    pub fn running_in(&self, worktree: &Path) -> usize {
        (self.states(&HostId::This)).map_or(0, |states| states.count_in(worktree))
    }
}

impl Shell {
    /// Opens a shell in the selected checkout, on its host, in a new tab, named after the host's
    /// shell and the next free number.
    pub fn new_terminal(&mut self, cx: &mut Context<Self>) {
        let Some(worktree) = self.workspace.branch().map(BranchUnit::seat) else {
            return;
        };
        self.open_terminal(&worktree, Naming::Shell, Program::Shell, None, (true, false), cx);
    }

    /// Runs `script` through this machine's login shell in its checkout at `worktree`, in a new
    /// tab called after it: it runs again each time a person asks.
    pub fn run_script(
        &mut self,
        worktree: impl AsRef<Path>,
        script: &ProjectScript,
        cx: &mut Context<Self>,
    ) {
        let name = terminal::name_after(&script.name).unwrap_or_else(|| "script".to_owned());
        let program = Program::Line(script.command.clone());
        let worktree = Seat::here(worktree.as_ref());
        self.open_terminal(&worktree, Naming::After(name), program, None, (true, false), cx);
    }

    /// Opens a terminal in the checkout `worktree`, by its host's daemon, in a new tab that's
    /// shown and takes the keyboard when `shown`, else only joins the checkout's tabs, called as
    /// `name` says and running `program`, `typed` typed into it once it's at its prompt, and
    /// counted against the worktree's `HELD_TERMINALS` when it's `held`, opened for a held seat.
    /// The tab's pane once it's added; `None` when the host has no daemon to ask or the checkout
    /// isn't listed.
    pub(crate) fn open_terminal(
        &mut self,
        worktree: &Seat,
        name: Naming,
        program: Program,
        typed: Option<String>,
        (shown, held): (bool, bool),
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let host = worktree.host;
        self.terminals.client(&host)?;
        self.watch_terminals(host, cx);
        let title = tab_title(&name);
        let selector = Selector::Path(worktree.path.clone());
        let request = OpenRequest {
            respawn: true,
            held,
            ..OpenRequest::new(Place::worktree(selector), name, program)
        };
        let id = self.terminals.add(host, Source::Open(Box::new(request)));
        if let Some(typed) = typed {
            self.terminals.typing.insert(id, typed);
        }
        let pane = (self.workspace).add_terminal_tab(worktree, id, title.into(), shown);
        if shown && pane.is_some() {
            self.keys_to_shown_tab(cx);
        }
        cx.notify();
        pane
    }

    /// Shows `host`'s terminal `handle`: the tab showing it already, or a new tab on its
    /// checkout. The pane showing it; `None` when the daemon hasn't said it runs such a
    /// terminal.
    pub(crate) fn reveal_terminal(
        &mut self,
        host: HostId,
        handle: &Handle,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Some(id) = self.terminals.tab_of(host, handle) {
            let (at, pane) = self.workspace.find_pane(|pane| pane.terminal() == Some(id))?;
            self.workspace.select_tab(at.0, at.1, at.2);
            cx.notify();
            return Some(pane);
        }
        let state = self.terminals.state(&host, handle)?;
        let (worktree, name) = (state.worktree.clone()?, state.name.clone());
        let source = Source::Existing {
            handle: handle.clone(),
            name: name.clone(),
            name_from: state.name_from,
        };
        let id = self.terminals.add(host, source);
        let seat = Seat {
            host,
            path: worktree,
        };
        let pane = self.workspace.add_terminal_tab(&seat, id, name.into(), true);
        cx.notify();
        pane
    }

    /// Where the tab showing `host`'s terminal `handle` is, as `(project, branch, tab)`, if one
    /// does.
    pub(crate) fn terminal_tab(&self, host: HostId, handle: &Handle) -> Option<(usize, usize, usize)> {
        let id = self.terminals.tab_of(host, handle)?;
        let shown = self.workspace.find_pane(|pane| pane.terminal() == Some(id));
        shown.map(|(at, _)| at)
    }

    /// Whether this machine's terminal `handle` draws a chat's CLI, once its daemon has said it
    /// runs it.
    pub(crate) fn terminal_draws_chat(&self, handle: &Handle) -> Option<bool> {
        Some(self.terminals.state(&HostId::This, handle)?.chat.is_some())
    }

    /// What `host`'s daemon says its terminal `handle` is called, and the checkout it runs in.
    pub(crate) fn terminal_named(&self, host: HostId, handle: &Handle) -> Option<(&str, Option<&Path>)> {
        let state = self.terminals.state(&host, handle)?;
        Some((&state.name, state.worktree.as_deref()))
    }
}
