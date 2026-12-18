//! A worktree in a container on a server (`docs/cloud.md` 6.1), as the window offers it: what its
//! row says while its container is made, and **Try Again** once a step failed (`row`); **Restart
//! Container** in its menu; the chat New Worktree opens on it, which waits for its container to
//! run and takes no tab the person opened meanwhile; and the chat whose agent sets the project's
//! environment up in one, which Set Up Environment starts at once and tells what to do once its
//! container runs (`set_up`, 4.2). What a chat in one can choose from is asked for once it runs
//! too, as the provider runs there to answer. The server does each, and the window hears how the
//! container stands in its listing.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::{Action, Context, Div, Entity, InteractiveElement as _, Window};
use koyo_agent::ids::ThreadId;
use koyo_agent::model::Prompt;
use koyo_workspace_control::ContainerState;

use crate::chat::Chats;
use crate::modal;
use crate::model::{Tab, Win};
use crate::place::{HostId, WorktreeId};
use crate::workspace_service::on_host;

use super::{Shared, Shell};

mod row;
mod set_up;
#[cfg(test)]
mod tests;

pub(crate) use row::lines;

/// Whether a worktree's container is being made or started among `shared`'s, its row counting
/// the time its step takes.
pub(super) fn working(shared: &Shared) -> bool {
    let units = shared.workspace.projects.iter().flat_map(|project| &project.branches);
    units.into_iter().any(|unit| matches!(unit.container, Some(ContainerState::Working { .. })))
}

/// Takes the making of the worktree's container from the step that failed.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = containers, no_json)]
pub struct TryContainerAgain(pub WorktreeId);

/// Stops and starts the worktree's container, its `start` run again.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = containers, no_json)]
pub struct RestartContainer(pub WorktreeId);

/// What the window does with a container's actions, wherever they land.
pub(super) fn handle_actions(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(cx.listener(|this, TryContainerAgain(worktree): &TryContainerAgain, window, cx| {
        this.ask_container(worktree, Ask::TryAgain, window, cx);
    }))
    .on_action(cx.listener(|this, RestartContainer(worktree): &RestartContainer, window, cx| {
        this.ask_container(worktree, Ask::Restart, window, cx);
    }))
}

/// What the app does on a new worktree once its container runs.
pub(crate) enum Opening {
    /// Opens a chat on it: where the person is in the window, while it's the worktree the window
    /// selects and they've opened nothing in it, else among its tabs, after any they opened,
    /// which stays shown.
    NewChat(Win),
    /// Says `prompt` to its chat `thread`, made already, whose agent starts then.
    Send { thread: ThreadId, prompt: Prompt },
}

/// What the window asks of the server a worktree's container is on.
#[derive(Clone, Copy)]
enum Ask {
    TryAgain,
    Restart,
}

impl Ask {
    /// The title of what the window says when the server couldn't be asked, or refused.
    fn failed(self) -> &'static str {
        match self {
            Ask::TryAgain => "Couldn't try again",
            Ask::Restart => "Couldn't restart the container",
        }
    }
}

impl Shell {
    /// Asks the server the worktree `worktree` is on to do `ask` with its container, saying over
    /// `window` why it couldn't be asked, or the server's refusal. How the container stands then,
    /// its listing says.
    fn ask_container(
        &mut self,
        worktree: &WorktreeId,
        ask: Ask,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((unit, project)) = self.shared.read(cx).moved(worktree) else {
            return;
        };
        let worktree = worktree.clone();
        let asking = on_host(&unit.host, cx, move |client| match ask {
            Ask::TryAgain => client.try_container_again(&project.path, &worktree),
            Ask::Restart => client.restart_container(&project.path, &worktree),
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = asking.await {
                cx.update(|window, cx| modal::alert(ask.failed(), error, window, cx)).ok();
            }
        })
        .detach();
    }
}

impl Shared {
    /// Does `opening` on the new worktree `made`: at once while it runs, as a folder does, else
    /// once its container runs (`open_chats_now_running`).
    pub(crate) fn once_running(
        &mut self,
        made: WorktreeId,
        opening: Opening,
        cx: &mut Context<Self>,
    ) {
        if self.waits_to_run(&made) {
            self.chats_once_running.push((made, opening));
        } else {
            self.open_now(&made, opening, cx);
        }
    }

    /// Does what waits on each new worktree whose container is to run, once it does. One no
    /// longer listed has nothing done.
    pub(crate) fn open_chats_now_running(&mut self, cx: &mut Context<Self>) {
        for (made, opening) in std::mem::take(&mut self.chats_once_running) {
            if self.workspace.unit_of(&made).is_none() {
                continue;
            }
            if self.waits_to_run(&made) {
                self.chats_once_running.push((made, opening));
            } else {
                self.open_now(&made, opening, cx);
            }
        }
    }

    /// Does `opening` on the worktree `made`, which runs: its chat opened (`open_made_chat`), or
    /// its chat told what to do.
    fn open_now(&mut self, made: &WorktreeId, opening: Opening, cx: &mut Context<Self>) {
        let Some(at) = self.workspace.unit_of(made) else {
            return;
        };
        match opening {
            Opening::NewChat(by) => self.open_made_chat(at, by, cx),
            Opening::Send { thread, prompt } => {
                let seat = self.workspace.projects[at.0].branches[at.1].seat();
                self.tell_agent(&seat, &thread, prompt, cx);
            }
        }
    }

    /// Opens New Worktree's chat on the worktree at `at` once it runs, which may be minutes after
    /// it was made: where the person is in window `by`, while it's open, selects the worktree and
    /// they've opened nothing in it, in the launcher's place, as on this Mac, the chat's prompt
    /// taking the keyboard; else among its tabs, held by the window holding the worktree, after
    /// any they opened meanwhile, which stays shown and keeps their keys.
    fn open_made_chat(&mut self, at: (usize, usize), by: Win, cx: &mut Context<Self>) {
        let opened = self.workspace.projects[at.0].branches[at.1].holds_opened_tab();
        let pane = self.chat_pane(cx);
        let shell = self.window(by).map(|(_, shell)| shell);
        if let Some(shell) = shell
            && !opened
            && self.workspace.selected_checkout(by) == Some(at)
        {
            cx.defer(move |cx| {
                let _ = shell.update(cx, |shell, cx| shell.open_new_chat(pane, cx));
            });
            return;
        }
        let held = self.workspace.unit_holder(at.0, at.1);
        let Some(unit) = self.workspace.unit_mut(at.0, at.1) else {
            return;
        };
        if opened {
            unit.push(Tab::Single(pane), held);
        } else {
            unit.open(held, usize::MAX, Tab::Single(pane));
        }
    }

    /// Whether the worktree `worktree` has a container that doesn't run yet.
    fn waits_to_run(&self, worktree: &WorktreeId) -> bool {
        let Some((project, branch)) = self.workspace.unit_of(worktree) else {
            return false;
        };
        self.workspace.projects[project].branches[branch].waits_to_run()
    }

    /// Tells each host's chats which of its checkouts are in a container that doesn't run yet,
    /// as the app lists them: what a chat in one can choose from is asked for once it runs,
    /// as the chat is told what to do then (`Chats::wait_for_containers`).
    pub(crate) fn tell_chats_what_waits(&mut self, cx: &mut Context<Self>) {
        let mut waiting: HashMap<HostId, HashSet<PathBuf>> = HashMap::new();
        let units = self.workspace.projects.iter().flat_map(|project| &project.branches);
        for unit in units.filter(|unit| unit.waits_to_run()) {
            waiting.entry(unit.host).or_default().insert(unit.worktree.path.clone());
        }
        let hosts: Vec<(HostId, Entity<Chats>)> =
            (self.chat_tabs.hosts()).map(|(host, chats)| (host, chats.clone())).collect();
        for (host, chats) in hosts {
            let waiting = waiting.remove(&host).unwrap_or_default();
            chats.update(cx, |chats, cx| chats.wait_for_containers(waiting, cx));
        }
    }
}
