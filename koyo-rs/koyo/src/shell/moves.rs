//! Moving a worktree to another host of the pool (`docs/hosts.md` 4, 6.1 to 6.3), as the window
//! offers it: **Move to** in the worktree's menu (`menu`), each move there asked of the host the
//! worktree is on as the menu opens (`asks`), the sheet a move is confirmed in (`sheet`), and
//! what the worktree's row says while it moves (`row`), worded as 4.6 says (`words`). The host
//! the worktree is on does the move, and the window hears how it stands in its listing.

use std::sync::Arc;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyWindowHandle, App, Context, Div, InteractiveElement as _, Task, Window,
};
use koyo_workspace_control::{Client, ClientError, MoveId};

use crate::blocking;
use crate::hosts::{Host, Hosts};
use crate::modal::{self, Confirm, Tone};
use crate::model::BranchUnit;
use crate::place::{HostId, Seat, WorktreeId};
use crate::workspace_service;

use super::Shell;

mod asks;
mod menu;
mod row;
mod sheet;
#[cfg(test)]
mod tests;
mod words;

pub(crate) use asks::{Asks, Move};
pub(crate) use menu::{hosts, label};
pub(crate) use row::lines;
#[cfg(feature = "visual-check")]
pub(crate) use sheet::MoveSheet;
pub(crate) use words::HostName;

use words::Names;

/// Opens the sheet a move of the worktree to the host is confirmed in.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = moves, no_json)]
pub struct MoveWorktreeTo(pub WorktreeId, pub HostId);

/// Cancels the worktree's move while it waits for its chats.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = moves, no_json)]
pub struct CancelMove(pub WorktreeId);

/// Opens the sheet of the worktree's move that couldn't be made, asked again.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = moves, no_json)]
pub struct TryMoveAgain(pub WorktreeId);

/// Asks to discard what changed in the parked copy that stopped the worktree's move.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = moves, no_json)]
pub struct DiscardItsChanges(pub WorktreeId);

/// What the window does with a move's actions, wherever they land.
pub(super) fn handle_actions(root: Div, cx: &mut Context<Shell>) -> Div {
    root.on_action(cx.listener(|this, MoveWorktreeTo(worktree, to): &MoveWorktreeTo, window, cx| {
        this.open_move((worktree.clone(), *to), false, window, cx);
    }))
    .on_action(cx.listener(|this, CancelMove(worktree): &CancelMove, window, cx| {
        this.cancel_move(worktree, window, cx);
    }))
    .on_action(cx.listener(|this, TryMoveAgain(worktree): &TryMoveAgain, window, cx| {
        if let Some(to) = this.moving_to(worktree, cx) {
            this.open_move((worktree.clone(), to), true, window, cx);
        }
    }))
    .on_action(cx.listener(|this, DiscardItsChanges(worktree): &DiscardItsChanges, window, cx| {
        if let Some(to) = this.moving_to(worktree, cx) {
            this.ask_to_discard(&(worktree.clone(), to), window, cx);
        }
    }))
}

/// Has `host`'s workspace service do `call`, off the main thread: done with what it answered.
fn on_host<T: Send + 'static>(
    host: &HostId,
    cx: &App,
    call: impl FnOnce(&Client) -> Result<T, ClientError> + Send + 'static,
) -> Task<Result<T, String>> {
    let workspace = Hosts::global(cx).get(host).and_then(Host::workspace);
    let Some(client) = workspace.map(Arc::clone) else {
        return Task::ready(Err(workspace_service::unreached()));
    };
    blocking::spawn(cx.background_executor(), move |_| {
        call(&client).map_err(|error| error.to_string())
    })
}

impl Shell {
    /// The worktree `worktree`, and its project's main checkout on the host it's on, by which
    /// that host knows the project.
    fn moved(&self, worktree: &WorktreeId) -> Option<(&BranchUnit, Seat)> {
        let (project, branch) = self.workspace.unit_of(worktree)?;
        let project = &self.workspace.projects[project];
        let unit = &project.branches[branch];
        let part = project.part(&unit.host)?;
        Some((unit, part.seat.clone()))
    }

    /// **Move to** in the menu of the worktree `worktree`, while it can move.
    pub(crate) fn move_to(&self, worktree: &WorktreeId, cx: &App) -> Option<NativeMenu> {
        let (unit, _) = self.moved(worktree)?;
        menu::move_to(unit, cx)
    }

    /// The host the worktree `worktree` moves to, or was to.
    fn moving_to(&self, worktree: &WorktreeId, cx: &App) -> Option<HostId> {
        let (unit, _) = self.moved(worktree)?;
        let to = unit.moving.as_ref()?.to;
        Some(Hosts::global(cx).id_of(to))
    }

    /// Asks the host the worktree `worktree` is on what moving it to each host that can take it
    /// would do, as its menu opens.
    pub(crate) fn ask_moves(&mut self, worktree: &WorktreeId, cx: &mut Context<Self>) {
        let Some((unit, _)) = self.moved(worktree) else {
            return;
        };
        if unit.is_main() {
            return;
        }
        for (to, why) in menu::destinations(&unit.host, cx) {
            if why.is_none() {
                self.ask_move((worktree.clone(), to), cx);
            }
        }
    }

    /// Asks the host the worktree of `of` is on what moving it to the host of `of` would do.
    fn ask_move(&mut self, of: Move, cx: &mut Context<Self>) {
        let Some((unit, project)) = self.moved(&of.0) else {
            return;
        };
        let to = Hosts::global(cx).key_of(&of.1);
        let worktree = of.0.clone();
        let asking = match to {
            Some(to) => on_host(&unit.host, cx, move |client| {
                client.ask_move(&project.path, &worktree, to)
            }),
            None => Task::ready(Err(workspace_service::unreached())),
        };
        self.moves.update(cx, |asks, cx| asks.ask(of, asking, cx));
    }

    /// Opens the sheet the move `of` is confirmed in, over `window`, with what its host answered
    /// as the worktree's menu opened, or asked again when `fresh`, or when it wasn't asked. None
    /// opens for a host the pool has no key of: this Mac with remote access off, which no move
    /// goes to.
    pub(crate) fn open_move(
        &mut self,
        of: Move,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((unit, _)) = self.moved(&of.0) else {
            return;
        };
        let Some(to_key) = Hosts::global(cx).key_of(&of.1) else {
            return;
        };
        let names = Names {
            branch: unit.name().to_string(),
            from: HostName::of(&unit.host, cx),
            to: HostName::of(&of.1, cx),
            to_key,
        };
        let chats = (self.chat_tabs.of(&unit.host))
            .map_or(0, |chats| chats.read(cx).latest_first(Some(&unit.seat().path)).len());
        if fresh || self.moves.read(cx).said(&of).is_none() {
            self.ask_move(of.clone(), cx);
        }
        let (shell, asks) = (cx.weak_entity(), self.moves.clone());
        sheet::open(shell, (asks, of), (names, chats), window, cx);
    }

    /// Starts the move `of` with the ignored files `files`: done once its host has it under way,
    /// or with why it couldn't.
    pub(crate) fn start_move(
        &mut self,
        (worktree, to): &Move,
        files: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<MoveId, String>> {
        let Some((unit, project)) = self.moved(worktree) else {
            return Task::ready(Err("The worktree isn't in the window any more.".to_owned()));
        };
        let Some(to) = Hosts::global(cx).key_of(to) else {
            return Task::ready(Err(workspace_service::unreached()));
        };
        let worktree = worktree.clone();
        on_host(&unit.host, cx, move |client| {
            client.start_move(&project.path, &worktree, to, files)
        })
    }

    /// Cancels the move of the worktree `worktree` while it waits, saying over `window` why it
    /// couldn't be.
    fn cancel_move(&mut self, worktree: &WorktreeId, window: &mut Window, cx: &mut Context<Self>) {
        let Some((unit, project)) = self.moved(worktree) else {
            return;
        };
        let worktree = worktree.clone();
        let cancelling = on_host(&unit.host, cx, move |client| {
            client.cancel_move(&project.path, &worktree)
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = cancelling.await {
                cx.update(|window, cx| modal::alert("Couldn't cancel the move", error, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Asks over `window`, as Koyo does before discarding, to discard what changed in the copy of
    /// the worktree parked on the host the move `of` goes to (`docs/hosts.md` 4.6).
    pub(crate) fn ask_to_discard(
        &mut self,
        of: &Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((unit, _)) = self.moved(&of.0) else {
            return;
        };
        let (branch, to) = (unit.name(), HostName::of(&of.1, cx));
        let question = Confirm {
            title: format!("Discard the changes to {}'s copy of {branch}?", to.within),
            text: format!(
                "What changed in it after the work left it is lost. Then {branch} can move to {}.",
                to.within
            ),
            yes: "Discard Changes",
            no: "Cancel",
            tone: Tone::Danger,
        };
        let (of, shell, over) = (of.clone(), cx.weak_entity(), window.window_handle());
        let discard = move |cx: &mut App| {
            (shell.update(cx, |shell, cx| shell.discard_parked_changes(of, over, cx))).ok();
        };
        modal::confirm(question, discard, window, cx);
    }

    /// Discards what changed in the copy of the move `of`'s worktree parked on the host it goes
    /// to; discarded, the move's sheet opens again over `over`, asked again, and `over` says why
    /// when it wasn't.
    fn discard_parked_changes(&mut self, of: Move, over: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some((project, _)) = self.workspace.unit_of(&of.0) else {
            return;
        };
        let (key, worktree) = (self.workspace.projects[project].key.clone(), of.0.clone());
        let discarding = on_host(&of.1, cx, move |client| {
            client.discard_parked_changes(&key, &worktree)
        });
        cx.spawn(async move |shell, cx| {
            let discarded = discarding.await;
            over.update(cx, |_, window, cx| match discarded {
                Ok(()) => {
                    (shell.update(cx, |shell, cx| shell.open_move(of, true, window, cx))).ok();
                }
                Err(error) => modal::alert("Couldn't discard the changes", error, window, cx),
            })
            .ok();
        })
        .detach();
    }
}
