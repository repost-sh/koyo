//! Moving a worktree to another host of the pool (`docs/hosts.md` 4, 6.1 to 6.3), as the window
//! offers it: **Move to** in the worktree's menu (`menu`), this Mac and the person's Linux servers,
//! which New Worktree lists too (`servers`), every move there asked of the host the worktree is on
//! at once as the menu opens (`asks`), the sheet a move is confirmed in (`sheet`), and what the
//! worktree's row says while it moves (`row`), worded as 4.6 says (`words`). The host the
//! worktree is on does the move, and the window hears how it stands in its listing.

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{
    Action, AnyWindowHandle, App, Context, Div, InteractiveElement as _, Task, Window,
};
use koyo_workspace_control::MoveId;

use crate::hosts::Hosts;
use crate::modal::{self, Confirm, Tone};
use crate::model::BranchUnit;
use crate::place::{HostId, Seat, WorktreeId};
use crate::workspace_service::{self, on_host};

use super::{Shared, Shell};

mod asks;
mod menu;
mod row;
mod servers;
mod sheet;
#[cfg(test)]
mod tests;
mod words;

pub(crate) use asks::{Asks, Move};
pub(crate) use menu::{Item, destinations};
pub(crate) use row::lines;
#[cfg(test)]
pub(crate) use servers::Server;
pub(crate) use servers::{NO_SERVER, servers};
#[cfg(feature = "visual-check")]
pub(crate) use sheet::MoveSheet;
pub(crate) use words::named;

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

impl Shared {
    /// The worktree `worktree`, and its project's main checkout on the host it's on, by which
    /// that host knows the project.
    pub(super) fn moved(&self, worktree: &WorktreeId) -> Option<(&BranchUnit, Seat)> {
        let (project, branch) = self.workspace.unit_of(worktree)?;
        let project = &self.workspace.projects[project];
        let unit = &project.branches[branch];
        let part = project.part(&unit.host)?;
        Some((unit, part.seat.clone()))
    }

    /// Why the worktree `worktree` can't be removed while its move waits or is under way, as
    /// the app words it (`docs/hosts.md` 6.5); none while it doesn't move.
    pub(crate) fn unremovable(&self, worktree: &WorktreeId, cx: &App) -> Option<String> {
        let (unit, _) = self.moved(worktree)?;
        let moving = unit.moving.as_ref()?;
        moving.state.unremovable(&words::moved_to(unit, moving.to, cx))
    }
}

impl Shell {
    /// **Move to** in the menu of the worktree `worktree`, while it can move.
    pub(crate) fn move_to(&self, worktree: &WorktreeId, cx: &App) -> Option<NativeMenu> {
        let (unit, _) = self.shared.read(cx).moved(worktree)?;
        menu::move_to(unit, cx)
    }

    /// The host the worktree `worktree` moves to, or was to.
    fn moving_to(&self, worktree: &WorktreeId, cx: &App) -> Option<HostId> {
        let (unit, _) = self.shared.read(cx).moved(worktree)?;
        let to = unit.moving.as_ref()?.to;
        Some(Hosts::global(cx).id_of(to))
    }

    /// Asks the host the worktree `worktree` is on what moving it to each other host would do,
    /// as its menu opens, when one can take it.
    pub(crate) fn ask_moves(&mut self, worktree: &WorktreeId, cx: &mut Context<Self>) {
        let Some((unit, _)) = self.shared.read(cx).moved(worktree) else {
            return;
        };
        let listed = destinations(&unit.host, cx);
        let asks = !unit.is_main() && listed.iter().any(Item::moves_the_work);
        if asks {
            self.ask_move(worktree.clone(), cx);
        }
    }

    /// Asks the host the worktree `worktree` is on what moving it to each other host would do.
    fn ask_move(&mut self, worktree: WorktreeId, cx: &mut Context<Self>) {
        let Some((unit, project)) = self.shared.read(cx).moved(&worktree) else {
            return;
        };
        let asked = worktree.clone();
        let asking = on_host(&unit.host, cx, move |client| {
            client.ask_move(&project.path, &asked)
        });
        self.moves.update(cx, |asks, cx| asks.ask(worktree, asking, cx));
    }

    /// Opens the sheet the move `of` is confirmed in, over `window`, with what its host answered
    /// as the worktree's menu opened, or asked again when `fresh`, or when it wasn't asked.
    pub(crate) fn open_move(
        &mut self,
        of: Move,
        fresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((unit, _)) = self.shared.read(cx).moved(&of.0) else {
            return;
        };
        let naming = words::naming(&unit.name(), &unit.host, &of.1, cx);
        if fresh || self.moves.read(cx).said(&of.0).is_none() {
            self.ask_move(of.0.clone(), cx);
        }
        let (shell, asks) = (cx.weak_entity(), self.moves.clone());
        sheet::open(shell, (asks, of), naming, window, cx);
    }

    /// Starts the move `of` with the ignored files `files`: done once its host has it under way,
    /// or with why it couldn't.
    pub(crate) fn start_move(
        &mut self,
        (worktree, to): &Move,
        files: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<MoveId, String>> {
        let Some((unit, project)) = self.shared.read(cx).moved(worktree) else {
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
        let Some((unit, project)) = self.shared.read(cx).moved(worktree) else {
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
        let Some((unit, _)) = self.shared.read(cx).moved(&of.0) else {
            return;
        };
        let (branch, to) = (unit.name(), named(&of.1, cx));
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
        let workspace = &self.shared.read(cx).workspace;
        let Some((project, _)) = workspace.unit_of(&of.0) else {
            return;
        };
        let (key, worktree) = (workspace.projects[project].key.clone(), of.0.clone());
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
