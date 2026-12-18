//! A command typed into a new shell, as the launcher runs one (`docs/new-tab.md` 2): the shell
//! opens as any does, and once the daemon says it's idle the command is typed into it with Enter,
//! so it shows at the prompt and goes into the shell's own history, and the shell stays when it's
//! done. Typed before the prompt, the terminal would echo it above the prompt.

use gpui_kit::{AppContext as _, Context};
use koyo_term_control::{Handle, Naming, Program, SendRequest, Status, terminal};

use crate::model::BranchUnit;
use crate::place::HostId;
use crate::shell::{Shared, Shell};

impl Shell {
    /// Opens a shell in the selected checkout, on its host, in a new tab named after `line`, or
    /// after the shell when `line` gives no name, and types `line` into it once it's at its
    /// prompt.
    pub(crate) fn run_in_new_terminal(&mut self, line: String, cx: &mut Context<Self>) {
        let Some(worktree) = (self.shared.read(cx).workspace)
            .branch(self.win)
            .map(BranchUnit::seat)
        else {
            return;
        };
        let name = terminal::name_after(&line).map_or(Naming::Shell, Naming::After);
        self.open_terminal(&worktree, name, Program::Shell, Some(line), true, cx);
    }
}

impl Shared {
    /// What waits to be typed goes into each terminal the daemon now says is idle: at its prompt,
    /// as a shell's marks tell, or quiet, the most a shell without them says. Asking for input is
    /// a bell or a notice, not a prompt. Called as a terminal opens and as its status changes.
    pub(super) fn type_waiting(&mut self, cx: &mut Context<Self>) {
        if self.terminals.typing.is_empty() {
            return;
        }
        let terminals = &self.terminals;
        let ready: Vec<(u64, HostId, Handle)> = (terminals.typing.keys())
            .filter(|id| {
                (terminals.state_of(**id)).is_some_and(|state| state.status == Status::Idle)
            })
            .filter_map(|id| {
                let (host, handle) = terminals.terminal_of(*id)?;
                Some((*id, host, handle.clone()))
            })
            .collect();
        for (id, host, handle) in ready {
            if let Some(line) = self.terminals.typing.remove(&id) {
                self.type_line(host, handle, line, cx);
            }
        }
    }

    /// Types `line` into `host`'s terminal `handle`, then Enter.
    fn type_line(&mut self, host: HostId, handle: Handle, line: String, cx: &mut Context<Self>) {
        let Some(client) = self.terminals.client(&host) else {
            return;
        };
        let send = SendRequest {
            handle,
            text: Some(line),
            paste: None,
            keys: Vec::new(),
            enter: true,
            interrupt: false,
        };
        cx.background_spawn(async move {
            if let Err(error) = client.connection_now().and_then(|session| session.send(&send)) {
                log::warn!("couldn't type the command into its terminal: {error}");
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use gpui_kit::TestAppContext;
    use koyo_term::Source;
    use koyo_term_control::{Account, Actor, Control, NameFrom, Size, TerminalRecord};

    use super::*;
    use crate::test_support::{repo, shell_with, status_event};

    /// Terminal `handle`, a login shell at `status`.
    fn record(handle: &Handle, status: Status) -> TerminalRecord {
        TerminalRecord {
            handle: handle.clone(),
            worktree: None,
            name: "zsh".into(),
            title: None,
            cwd: "/w".into(),
            runs_in: "/w".into(),
            command: vec![],
            env: BTreeMap::new(),
            account: Account::InUse,
            size: Size::default(),
            labels: BTreeSet::new(),
            created_ms: 1,
            created_by: Actor::system(),
            incarnation: 1,
            pid: Some(42),
            exit: None,
            status,
            status_reason: String::new(),
            last_exit: None,
            progress: None,
            control: Control::default(),
            attached_clients: 1,
            last_output_ms: 1,
            pinned: None,
            chat: None,
            name_from: NameFrom::Given,
            lead: None,
        }
    }

    #[gpui_kit::test]
    fn a_command_waits_while_its_shell_starts_or_rings_and_goes_once_it_is_idle(
        cx: &mut TestAppContext,
    ) {
        let root = repo("typing-waits", &[("README.md", "hi\n")]);
        let (_, shell) = shell_with(&[&root], cx);
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                let handle = Handle::generate();
                let source = Source::Existing {
                    handle: handle.clone(),
                    name: "zsh".into(),
                    name_from: NameFrom::Made,
                };
                let id = shared.terminals.add(HostId::This, source);
                shared.terminals.typing.insert(id, "echo hi".into());
                shared.terminals.heard_of(&record(&handle, Status::Running));
                shared.type_waiting(cx);
                assert!(
                    shared.terminals.typing.contains_key(&id),
                    "still starting up"
                );
                let now = |status, reason| status_event(&handle.0, status, reason);
                let here = HostId::This;
                (shared.terminals.of_mut(here).states).apply(&now(Status::NeedsInput, "bell"));
                shared.type_waiting(cx);
                assert!(
                    shared.terminals.typing.contains_key(&id),
                    "a bell isn't a prompt"
                );
                (shared.terminals.of_mut(here).states).apply(&now(Status::Idle, "prompt"));
                shared.type_waiting(cx);
                assert!(shared.terminals.typing.is_empty(), "typed at the prompt");
            });
        });
    }
}
