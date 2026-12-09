//! A worktree in a container on a server (`docs/cloud.md` 6.1), as the window offers it: what its
//! row says while its container is made, and **Try Again** once a step failed (`row`); **Restart
//! Container** in its menu; and the chat New Worktree opens on it, which waits for its container
//! to run. The server does each, and the window hears how the container stands in its listing.

use gpui_kit::{Action, Context, Div, InteractiveElement as _, Window};
use koyo_workspace_control::ContainerState;

use crate::modal;
use crate::model::{PaneKind, Tab};
use crate::place::WorktreeId;
use crate::workspace_service::on_host;

use super::Shell;

mod row;
#[cfg(test)]
mod tests;

pub(crate) use row::lines;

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
        let Some((unit, project)) = self.moved(worktree) else {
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

    /// Opens a chat on the new worktree `made`, which is selected: at once while it runs, as a
    /// folder does, else once its container runs (`open_chats_now_running`).
    pub(crate) fn chat_once_running(&mut self, made: WorktreeId, cx: &mut Context<Self>) {
        if self.waits_to_run(&made) {
            self.chats_once_running.push(made);
        } else {
            self.new_tab(PaneKind::Chat, cx);
        }
    }

    /// Opens the chat of each new worktree that waits for its container to run, once it does:
    /// where the person is when it's the one selected, else among its tabs. One no longer listed
    /// has none.
    pub(crate) fn open_chats_now_running(&mut self, cx: &mut Context<Self>) {
        for made in std::mem::take(&mut self.chats_once_running) {
            let Some(at) = self.workspace.unit_of(&made) else {
                continue;
            };
            if self.waits_to_run(&made) {
                self.chats_once_running.push(made);
            } else if self.workspace.selected_checkout() == Some(at) {
                self.new_tab(PaneKind::Chat, cx);
            } else {
                let pane = self.chat_pane(cx);
                if let Some(unit) = self.workspace.unit_mut(at.0, at.1) {
                    unit.open(usize::MAX, Tab::Single(pane));
                }
            }
        }
    }

    /// Whether the worktree `worktree` has a container that doesn't run yet.
    fn waits_to_run(&self, worktree: &WorktreeId) -> bool {
        let Some((project, branch)) = self.workspace.unit_of(worktree) else {
            return false;
        };
        let container = &self.workspace.projects[project].branches[branch].container;
        container.as_ref().is_some_and(|state| *state != ContainerState::Running)
    }
}
