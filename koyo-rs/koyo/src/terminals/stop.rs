//! Stopping terminals from the app (`docs/terminals.md` 7.1, 9): the one shown, from its bar
//! or the Stop Terminal action; a tab's or a pane's, by closing it; or every terminal of a
//! checkout from its row's menu. A busy program asks first, and so does stopping a checkout's
//! terminals; stopping ends the program and closes the terminal in the daemon, whose word
//! takes its tab away unless closing it already has.

use std::collections::BTreeMap;
use std::sync::Arc;

use koyo_term::{Source, TermClient};

use gpui_kit::{AppContext as _, Context, Focusable as _, Window};
use koyo_term_control::{Handle, Naming, Status};

use super::states::State;
use super::{Shown, new_shell};
use crate::place::{HostId, Seat, WorktreeId};
use crate::shell::{Shared, Shell, confirm};

impl Shell {
    /// Stops the terminal of pane `id`, asking first when its program is busy.
    pub fn stop_terminal(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let shared = self.shared.read(cx);
        let Some((host, handle)) =
            (shared.terminals.terminal_of(id)).map(|(host, handle)| (host, handle.clone()))
        else {
            return;
        };
        let Some(state) = shared.terminals.state(&host, &handle) else {
            return;
        };
        if !busy(state) {
            return (self.shared).update(cx, |shared, cx| {
                shared.close_terminals(host, vec![handle], cx);
            });
        }
        let question = format!("Stop {}?", state.name);
        let detail = format!("Its program is {}; it ends.", doing(state));
        self.ask_to_stop(&question, &detail, (host, vec![handle]), window, cx);
    }

    /// Stops the terminal that has the keyboard, else the shown tab's first, as the Stop
    /// Terminal action does.
    pub fn stop_shown_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = (self.shared.read(cx).terminals.views.iter())
            .find(|(_, made)| made.view.focus_handle(cx).contains_focused(window, cx))
            .map(|(id, _)| *id);
        if let Some(id) = focused.or_else(|| Some(self.shared.read(cx).shown(self.win)?.0)) {
            self.stop_terminal(id, window, cx);
        }
    }

    /// Does `then` once the person has agreed to end what's running in the terminals of panes
    /// `ids`, which closing their tab or pane does, or at once when nothing is.
    pub(crate) fn ask_to_end_terminals(
        &mut self,
        ids: &[u64],
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shared = self.shared.read(cx);
        let busy: Vec<(&str, String)> = (ids.iter())
            .filter_map(|id| {
                let shown = shared.terminals.sources.get(id)?;
                match &shown.source {
                    Source::Existing { handle, name, .. } => {
                        match shared.terminals.state(&shown.host, handle) {
                            Some(state) => busy(state).then(|| (state.name.as_str(), doing(state))),
                            None => Some((name.as_str(), "not known yet".to_owned())),
                        }
                    }
                    Source::Open(_) => None,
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
            .map(|(_, state)| format!("{}: {}", state.name, doing(state)))
            .collect();
        let question = match terminals.len() {
            1 => "Stop the checkout's terminal?".to_owned(),
            count => format!("Stop the checkout's {count} terminals?"),
        };
        let detail = format!("{}. Their programs end.", listed.join(" · "));
        let handles = terminals.into_iter().map(|(handle, _)| handle).collect();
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
    /// Closes the terminals of panes `ids` in the daemon as their tab or pane closes, so they
    /// don't come back. The tab, should ⌘⇧T open it again, starts a new shell of the name.
    pub(crate) fn end_terminals(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        let panes: Vec<(Seat, u64)> = (self.workspace.terminal_tabs())
            .filter(|(_, id)| ids.contains(id))
            .map(|(unit, id)| (unit.seat(), id))
            .collect();
        let mut handles = Vec::new();
        for (worktree, id) in panes {
            let Some(Shown { host, source }) = self.terminals.sources.get(&id).cloned() else {
                continue;
            };
            match source {
                Source::Existing {
                    handle,
                    name,
                    name_from,
                } => {
                    handles.push((host, handle));
                    let shell = new_shell(&worktree.path, name, name_from);
                    let shell = Source::Open(Box::new(shell));
                    (self.terminals.sources).insert(id, Shown { host, source: shell });
                }
                Source::Open(request) => handles.extend(
                    (self.terminals.states(&host).into_iter())
                        .flat_map(|states| states.of_worktree(&worktree.path))
                        .find(|(_, state)| {
                            matches!(&request.name, Naming::Exactly(name) if *name == state.name)
                        })
                        .map(|(handle, _)| (host, handle)),
                ),
            }
        }
        self.close_on_hosts(handles, cx);
    }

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

    /// Closes each of `terminals`, by its host, in that host's daemon.
    pub(super) fn close_on_hosts(
        &mut self,
        terminals: Vec<(HostId, Handle)>,
        cx: &mut Context<Self>,
    ) {
        let mut by_host: BTreeMap<HostId, Vec<Handle>> = BTreeMap::new();
        for (host, handle) in terminals {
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
/// them, as for bash or a program run directly, idle only means quiet.
fn busy(state: &State) -> bool {
    match state.status {
        Status::Exited => false,
        Status::Idle => state.reason != "prompt",
        Status::Running | Status::NeedsInput | Status::Unknown => true,
    }
}

/// What the program is doing, as the question says it.
fn doing(state: &State) -> String {
    let status = super::header::words(state.status);
    if state.reason.is_empty() {
        status.to_string()
    } else {
        format!("{status}, {}", state.reason)
    }
}

#[cfg(test)]
pub(super) mod tests;
