//! Stopping terminals from the app (`docs/terminals.md` 7.1, 9): the one shown, from its bar
//! or the Stop Terminal action; a tab's or a pane's, by closing it; or every terminal of a
//! checkout from its row's menu. A busy program asks first, and so does stopping a checkout's
//! terminals; stopping ends the program and closes the terminal in the daemon, whose word
//! takes its tab away unless closing it already has.

use std::collections::BTreeMap;
use std::sync::Arc;

use koyo_term::TermClient;

use gpui_kit::{AppContext as _, Context, Focusable as _, Window};
use koyo_term_control::{Handle, Status, TerminalRecord};

use crate::model::TermRef;
use crate::place::{HostId, WorktreeId};
use crate::shell::{Shared, Shell, confirm};

impl Shell {
    /// Stops `terminal`, asking first when its program is busy.
    pub fn stop_terminal(
        &mut self,
        terminal: &TermRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shared = self.shared.read(cx);
        let Some(state) = shared.terminals.state(&terminal.host, &terminal.handle) else {
            return;
        };
        let (host, handle) = (terminal.host, terminal.handle.clone());
        if !busy(state) {
            return (self.shared).update(cx, |shared, cx| {
                shared.close_terminals(host, vec![handle], cx);
            });
        }
        let question = format!("Stop {}?", state.display_title());
        let detail = format!("Its program is {}; it ends.", doing(state));
        self.ask_to_stop(&question, &detail, (host, vec![handle]), window, cx);
    }

    /// Stops the terminal that has the keyboard, else the shown tab's first, as the Stop
    /// Terminal action does.
    pub fn stop_shown_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = (self.shared.read(cx).terminals.views.iter())
            .find(|(_, made)| made.view.focus_handle(cx).contains_focused(window, cx))
            .map(|(terminal, _)| terminal.clone());
        if let Some(terminal) = focused.or_else(|| Some(self.shared.read(cx).shown(self.win)?.0)) {
            self.stop_terminal(&terminal, window, cx);
        }
    }

    /// Does `then` once the person has agreed to end `terminals`, which closing their tab or pane
    /// does, or at once when there's nothing to agree to: a terminal group's terminals are asked
    /// about until their programs ended, as closing the group closes them all at once; one of its
    /// own only while its program is busy. One that ended for good, whose pane is to show a new
    /// shell, is asked about by no one.
    pub(crate) fn ask_to_end_terminals(
        &mut self,
        terminals: &[TermRef],
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shared = self.shared.read(cx);
        let busy: Vec<(&str, String)> = (terminals.iter())
            .filter(|terminal| !shared.terminals.renews(terminal))
            .filter_map(|terminal| {
                let asks = if shared.workspace.is_grouped(terminal) {
                    running
                } else {
                    busy
                };
                match shared.terminals.state(&terminal.host, &terminal.handle) {
                    Some(state) => asks(state).then(|| (state.display_title(), doing(state))),
                    None => Some((terminal.handle.as_str(), "not known yet".to_owned())),
                }
            })
            .collect();
        let question = match busy.as_slice() {
            [] => return then(self, window, cx),
            [(name, _)] => format!("Close {name}?"),
            several => format!("Close {} terminals?", several.len()),
        };
        let listed: Vec<String> = (busy.iter())
            .map(|(name, doing)| format!("{name}: {doing}"))
            .collect();
        let detail = format!("{}. Closing ends what's running.", listed.join(" · "));
        confirm(&question, &detail, "Close", then, window, cx);
    }

    /// Stops every terminal of the worktree `id`, on its host, once the person says so.
    pub fn stop_terminals_of(
        &mut self,
        id: &WorktreeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shared = self.shared.read(cx);
        let Some((project, branch)) = shared.workspace.unit_of(id) else {
            return;
        };
        let worktree = shared.workspace.projects[project].branches[branch].seat();
        let Some(states) = shared.terminals.states(&worktree.host) else {
            return;
        };
        let terminals = states.shells_of(&worktree.path);
        if terminals.is_empty() {
            return;
        }
        let listed: Vec<String> = (terminals.iter())
            .map(|state| format!("{}: {}", state.display_title(), doing(state)))
            .collect();
        let question = match terminals.len() {
            1 => "Stop the checkout's terminal?".to_owned(),
            count => format!("Stop the checkout's {count} terminals?"),
        };
        let detail = format!("{}. Their programs end.", listed.join(" · "));
        let handles = terminals.into_iter().map(|state| state.handle.clone()).collect();
        self.ask_to_stop(&question, &detail, (worktree.host, handles), window, cx);
    }

    fn ask_to_stop(
        &mut self,
        question: &str,
        detail: &str,
        (host, handles): (HostId, Vec<Handle>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stop = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.shared
                .update(cx, |shared, cx| shared.close_terminals(host, handles, cx));
        };
        confirm(question, detail, "Stop", stop, window, cx);
    }
}

impl Shared {
    /// Closes `host`'s terminals `handles` in its daemon; their tabs go when it says they
    /// closed.
    pub(super) fn close_terminals(
        &mut self,
        host: HostId,
        handles: Vec<Handle>,
        cx: &mut Context<Self>,
    ) {
        if handles.is_empty() {
            return;
        }
        let Some(client) = self.terminals.client(&host) else {
            return;
        };
        cx.background_spawn(async move { close_all(&client, handles) })
            .detach();
    }

    /// Closes each of `terminals` in its host's daemon.
    pub(crate) fn close_on_hosts(&mut self, terminals: Vec<TermRef>, cx: &mut Context<Self>) {
        let mut by_host: BTreeMap<HostId, Vec<Handle>> = BTreeMap::new();
        for TermRef { host, handle } in terminals {
            by_host.entry(host).or_default().push(handle);
        }
        for (host, handles) in by_host {
            self.close_terminals(host, handles, cx);
        }
    }
}

/// Closes `handles` in the daemon, waiting for each.
pub(crate) fn close_all(client: &Arc<TermClient>, handles: Vec<Handle>) {
    for handle in handles {
        if let Err(error) = client
            .connection_now()
            .and_then(|session| session.close_terminal(&handle))
        {
            log::warn!("couldn't stop {handle}: {error}");
        }
    }
}

/// Whether ending the terminal's program may cut something short: anything but a program
/// that ended or a shell at its prompt. Only a shell's marks say it's at its prompt; without
/// them, as for bash or a program run directly, it's only quiet.
fn busy(state: &TerminalRecord) -> bool {
    match state.status {
        Status::Exited | Status::Prompt => false,
        Status::Quiet | Status::Running | Status::NeedsInput | Status::Unknown => true,
    }
}

/// Whether the terminal's program hasn't ended.
fn running(state: &TerminalRecord) -> bool {
    state.status != Status::Exited
}

/// What the program is doing, as the question says it.
fn doing(state: &TerminalRecord) -> String {
    let status = super::header::words(state.status);
    if state.status_reason.is_empty() {
        status.to_string()
    } else {
        format!("{status}, {}", state.status_reason)
    }
}

#[cfg(test)]
pub(super) mod tests;
