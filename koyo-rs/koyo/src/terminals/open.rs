//! Terminals opened in tabs: a shell or a program, by the daemon of the checkout's host; and a
//! terminal a host's daemon runs already, shown where its tab is or in a new tab of its checkout.
//! The request says what is wanted, and the host builds what it runs and says what that is
//! (`docs/remote.md` 6.5). A terminal's tab comes once its daemon says it's open, with the handle
//! it gave it, which is how the window knows it from then on: there's no tab before, so nothing
//! shows while it opens, and one that couldn't be opened is said over the window that asked. A
//! command the launcher runs (`docs/new-tab.md` 2) is typed into a new shell by its daemon once
//! the shell is at its prompt (`Program::Typed`), so it goes into the shell's own history and
//! the shell stays when it's done. What the person opens is closed by its daemon once its program
//! ended as long ago as Settings → Terminal says, as the setting is when it's opened; what an
//! agent opens, it opens of the daemon itself, and it stays until it's closed.
//!
//! A pane that's there already and waits for a terminal, a chat's whose CLI starts as it's shown
//! (`chat.rs`) or one whose terminal ended for good (`renew.rs`), has it opened once (`open_for`):
//! should the pane go meanwhile, the terminal ends once it's open, so none is left running that no
//! pane shows.

use std::path::Path;

use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use koyo_term::TerminalView;
use koyo_term_control::{
    ClientError, CloseAfterExit, Handle, OpenRequest, Place, Program, Selector, TerminalRecord,
};

use super::Terminals;
use super::states::checkout;
use crate::model::{BranchUnit, Grouped, PaneKind, TermRef, Win};
use crate::place::{HostId, Seat};
use crate::settings::{self, ProjectScript};
use crate::shell::{Shared, Shell};

impl Terminals {
    /// The view of `terminal`, once it's made.
    pub fn view(&self, terminal: &TermRef) -> Option<Entity<TerminalView>> {
        self.views.get(terminal).map(|made| made.view.clone())
    }

    /// How many terminals `host`'s daemon has said run in its checkout at `worktree`, its chats'
    /// aside.
    pub fn running_in(&self, host: &HostId, worktree: &Path) -> usize {
        (self.states(host)).map_or(0, |states| states.count_in(worktree))
    }
}

/// Where a terminal opened goes: its checkout's terminal group, or a pane of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Goes {
    ToGroup,
    Alone,
}

/// What a pane that's there already waits to have opened for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Awaited {
    /// A new shell, for the pane that showed this terminal, which ended for good.
    Renewal(TermRef),
    /// The CLI of the chat of this id, for its pane on this host.
    Chat(HostId, String),
}

/// How what a pane waits for stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opening {
    UnderWay,
    /// It couldn't be opened, which was said: the pane isn't given another while it stays.
    Failed,
}

impl Shell {
    /// Opens a shell where the person asked for one (`open_where_asked`).
    pub fn new_terminal(&mut self, cx: &mut Context<Self>) {
        self.open_where_asked(Program::Shell, cx);
    }

    /// Opens a shell where the person asked for one (`open_where_asked`), its daemon typing `line`
    /// into it once it's at its prompt.
    pub(crate) fn run_in_new_terminal(&mut self, line: String, cx: &mut Context<Self>) {
        self.open_where_asked(Program::Typed(line), cx);
    }

    /// Opens a terminal running `program` in the selected checkout, on its host, where the person
    /// opens it (`opened_goes`).
    fn open_where_asked(&mut self, program: Program, cx: &mut Context<Self>) {
        let selected = self.shared.read(cx).workspace.branch(self.win).map(BranchUnit::seat);
        if let Some(seat) = selected {
            let goes = self.opened_goes(cx);
            self.open_terminal(&seat, program, goes, cx);
        }
    }

    /// Where a terminal the person opens goes: in the place of the launcher they're in on a side
    /// of a split, a place they made beside what's there, a pane of its own; else its checkout's
    /// terminal group.
    pub(crate) fn opened_goes(&self, cx: &Context<Self>) -> Goes {
        let by = self.win;
        let workspace = &self.shared.read(cx).workspace;
        if workspace
            .branch(by)
            .is_some_and(|unit| unit.in_split_launcher(by))
        {
            Goes::Alone
        } else {
            Goes::ToGroup
        }
    }

    /// Runs `script` through the login shell of the checkout's host, in its terminal group: it
    /// runs again each time a person asks. The checkout is the window's selected one when that's
    /// the folder named, so a chat on another host runs the command there.
    pub fn run_script(
        &mut self,
        worktree: impl AsRef<Path>,
        script: &ProjectScript,
        cx: &mut Context<Self>,
    ) {
        let path = worktree.as_ref();
        let seat = (self.shared.read(cx).workspace.branch(self.win))
            .filter(|unit| unit.worktree.path.as_path() == path)
            .map_or_else(|| Seat::here(path), BranchUnit::seat);
        let program = Program::Line(script.command.clone());
        self.open_terminal(&seat, program, Goes::ToGroup, cx);
    }

    /// Opens a terminal in the checkout at `seat`, by its host's daemon, running `program`, closed
    /// as Settings → Terminal says once it ends; once it's open, its tab comes where it `goes`, in
    /// the checkout's terminal group or in a pane of its own, shown, taking the keyboard. Nothing
    /// comes when the host has no daemon to ask.
    fn open_terminal(&mut self, seat: &Seat, program: Program, goes: Goes, cx: &mut Context<Self>) {
        let by = self.win;
        let close_after_exit = settings::get(cx).terminal_clean_up.close_after_exit();
        let request = opening(&seat.path, program, close_after_exit);
        let seat = seat.clone();
        self.shared.update(cx, |shared, cx| {
            shared.watch_terminals(seat.host, cx);
            let Some(opening) = shared.open_in_daemon(seat.host, request, cx) else {
                return;
            };
            cx.spawn(async move |this, cx| {
                let opened = opening.await;
                (this.update(cx, |this, cx| this.opened_tab(by, &seat, goes, opened, cx))).ok();
            })
            .detach();
        });
    }
}

/// What opens `program` in the checkout at `worktree`, closed `close_after_exit` once it ends.
pub(super) fn opening(
    worktree: &Path,
    program: Program,
    close_after_exit: CloseAfterExit,
) -> OpenRequest {
    let place = Place::worktree(Selector::Path(worktree.to_path_buf()));
    OpenRequest {
        close_after_exit,
        ..OpenRequest::new(place, program)
    }
}

impl Shared {
    /// Opens `request` in `host`'s daemon, off the app's thread: what its daemon says of the
    /// terminal once it's open. None when the host has no daemon to ask.
    pub(crate) fn open_in_daemon(
        &self,
        host: HostId,
        request: OpenRequest,
        cx: &App,
    ) -> Option<Task<Result<TerminalRecord, ClientError>>> {
        let client = self.terminals.client(&host)?;
        Some(cx.background_spawn(async move { client.connection_now()?.open(&request) }))
    }

    /// What opening a terminal in the checkout at `seat` for a new tab came to: once it's open,
    /// its tab on that checkout where it `goes`, shown in window `by` with the keyboard; one whose
    /// checkout went while it opened ends, as no tab shows it. Why it couldn't be opened is said
    /// over `by`.
    fn opened_tab(
        &mut self,
        by: Win,
        seat: &Seat,
        goes: Goes,
        opened: Result<TerminalRecord, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let record = match opened {
            Ok(record) => record,
            Err(error) => return self.couldnt_open(by, &error, cx),
        };
        self.terminals.of_mut(seat.host).states.upsert(&record);
        let terminal = TermRef {
            host: seat.host,
            handle: record.handle,
        };
        let pane = (self.show_held_terminal(by, &terminal, (goes, true), cx))
            .or_else(|| self.add_terminal_going(seat, terminal.clone(), (goes, true)));
        cx.notify();
        if pane.is_none() {
            return self.close_on_hosts(vec![terminal], cx);
        }
        if let Some((_, shell)) = self.window(by) {
            cx.defer(move |cx| {
                (shell.update(cx, Shell::keys_to_shown_tab)).ok();
            });
        }
    }

    /// Opens what `awaited` waits for in `host`'s daemon, as `request` says, unless it's under way
    /// or couldn't be opened already: once it's open, the pane waiting for it shows it
    /// (`settle`).
    pub(super) fn open_for(
        &mut self,
        awaited: Awaited,
        (host, request): (HostId, OpenRequest),
        cx: &mut Context<Self>,
    ) {
        if self.terminals.opening.contains_key(&awaited) {
            return;
        }
        let Some(opening) = self.open_in_daemon(host, request, cx) else {
            return;
        };
        self.terminals.opening.insert(awaited.clone(), Opening::UnderWay);
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            (this.update(cx, |this, cx| this.settle(awaited, host, opened, cx))).ok();
        })
        .detach();
    }

    /// What opening `awaited` on `host` came to. Open, the pane waiting for it shows it; with that
    /// pane gone, it ends. Not open, it's said over the window holding the pane: a pane whose
    /// terminal ended for good goes with it, and a chat's keeps its place, its CLI not asked for
    /// again while it stays.
    pub(super) fn settle(
        &mut self,
        awaited: Awaited,
        host: HostId,
        opened: Result<TerminalRecord, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let record = match opened {
            Ok(record) => record,
            Err(error) => return self.couldnt_settle(awaited, &error, cx),
        };
        self.terminals.opening.remove(&awaited);
        self.terminals.of_mut(host).states.upsert(&record);
        let now = TermRef {
            host,
            handle: record.handle,
        };
        let shown = match &awaited {
            Awaited::Renewal(was) => {
                let title = self.terminal_title(&now);
                let renewed = self.workspace.renew_terminal(was, now.clone(), title);
                if renewed {
                    self.terminals.renewing.remove(was);
                }
                renewed
            }
            Awaited::Chat(_, chat) => self.workspace.open_cli_chat(host, chat, now.clone()),
        };
        if !shown {
            self.close_on_hosts(vec![now], cx);
        }
        cx.notify();
    }

    /// `awaited` couldn't be opened, for `error`: said over the window holding the pane waiting
    /// for it, which goes when its terminal ended for good.
    fn couldnt_settle(&mut self, awaited: Awaited, error: &ClientError, cx: &mut Context<Self>) {
        let by = self.workspace.holder_of_pane(|found| match &awaited {
            Awaited::Renewal(was) => found.holds_terminal(was),
            Awaited::Chat(_, chat) => found.cli_chat().is_some_and(|cli| cli.chat.id == *chat),
        });
        self.couldnt_open(by, error, cx);
        match awaited {
            Awaited::Renewal(was) => {
                self.terminals.opening.remove(&Awaited::Renewal(was.clone()));
                self.terminals.renewing.remove(&was);
                self.workspace.let_go_terminal(&was);
                self.let_go_of_terminals_gone(cx);
            }
            chat @ Awaited::Chat(..) => {
                self.terminals.opening.insert(chat, Opening::Failed);
            }
        }
        cx.notify();
    }

    /// Says over window `by` that a terminal couldn't be opened, and why.
    fn couldnt_open(&self, by: Win, error: &ClientError, cx: &mut App) {
        self.alert_over(by, "Couldn't open a terminal", &error.to_string(), cx);
    }

    /// Adds `terminal` on the checkout `worktree` where it `goes`: its terminal group, or a pane
    /// of its own; shown when `shown`. The pane holding it, unless no such checkout is listed.
    pub(super) fn add_terminal_going(
        &mut self,
        worktree: &Seat,
        terminal: TermRef,
        (goes, shown): (Goes, bool),
    ) -> Option<u64> {
        let title = self.terminal_title(&terminal);
        let grouped = Grouped { terminal, title };
        match goes {
            Goes::ToGroup => self.workspace.add_terminal(worktree, grouped, shown),
            Goes::Alone => self.workspace.add_terminal_alone(worktree, grouped, shown),
        }
    }

    /// What `terminal`'s tab is called: what its daemon says it's called
    /// (`TerminalRecord::display_title`); while it hasn't said, what a terminal's tab is called
    /// before anything names it.
    pub(crate) fn terminal_title(&self, terminal: &TermRef) -> SharedString {
        let said = self.terminals.state(&terminal.host, &terminal.handle);
        let title = said.map_or(PaneKind::Terminal.new_tab_title(), TerminalRecord::display_title);
        SharedString::from(title.to_owned())
    }

    /// Shows `terminal` where it `goes`: the pane holding it already, taken out of its group into
    /// a pane of its own when it goes alone; or, held by no pane, its checkout's terminal group,
    /// which it joins, or a pane of its own. Selected in window `by`, and in its group, only when
    /// `shown`. The pane holding it; `None` when its daemon hasn't said it runs such a terminal,
    /// or its checkout isn't listed.
    pub(crate) fn reveal_terminal(
        &mut self,
        by: Win,
        terminal: &TermRef,
        goes: (Goes, bool),
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        if let Some(pane) = self.show_held_terminal(by, terminal, goes, cx) {
            return Some(pane);
        }
        let state = self.terminals.state(&terminal.host, &terminal.handle)?;
        let seat = Seat {
            host: terminal.host,
            path: checkout(state)?.to_path_buf(),
        };
        let pane = self.add_terminal_going(&seat, terminal.clone(), goes);
        cx.notify();
        pane
    }

    /// Shows `terminal` where it `goes`, as [`Shared::reveal_terminal`] does, when a pane holds
    /// it already: the pane holding it then. None when no pane does.
    fn show_held_terminal(
        &mut self,
        by: Win,
        terminal: &TermRef,
        (goes, shown): (Goes, bool),
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (_, held) = self.workspace.pane_of_terminal(terminal)?;
        let alone = (goes == Goes::Alone && self.workspace.is_grouped(terminal))
            .then(|| self.workspace.detach_terminal(terminal))
            .flatten();
        let pane = match alone {
            Some(alone) => alone,
            None if shown => self.workspace.show_terminal(by, terminal)?,
            None => held,
        };
        cx.notify();
        Some(pane)
    }

    /// Where the tab holding `host`'s terminal `handle` is, as `(project, branch, tab)`, if one
    /// does.
    pub(crate) fn terminal_tab(&self, host: HostId, handle: &Handle) -> Option<(usize, usize, usize)> {
        let terminal = TermRef {
            host,
            handle: handle.clone(),
        };
        self.workspace.pane_of_terminal(&terminal).map(|(at, _)| at)
    }

    /// Whether this machine's terminal `handle` draws a chat's CLI, once its daemon has said it
    /// runs it.
    pub(crate) fn terminal_draws_chat(&self, handle: &Handle) -> Option<bool> {
        Some(self.terminals.state(&HostId::This, handle)?.chat.is_some())
    }

    /// What `host`'s daemon says its terminal `handle` is called, and the checkout it runs in.
    pub(crate) fn terminal_named(&self, host: HostId, handle: &Handle) -> Option<(&str, Option<&Path>)> {
        let state = self.terminals.state(&host, handle)?;
        Some((state.display_title(), checkout(state)))
    }
}

#[cfg(test)]
mod tests;
