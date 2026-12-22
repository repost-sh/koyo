//! Panes: moved into a split, and taken out of one into a tab of their own.

use gpui_kit::{App, Context, Window};
use koyo_app_api::ControlError;
use koyo_app_api::ops::pane::{PaneDetachInput, PaneSplitInput};
use koyo_app_api::ops::shared::Edge;
use koyo_app_api::ops::shared::PanePlace;
use koyo_term_control::Handle;

use super::{info, open, select, try_update_shell};
use crate::model::{self, Tab, TermRef};
use crate::shell::Shell;

impl From<Edge> for model::Edge {
    fn from(edge: Edge) -> model::Edge {
        match edge {
            Edge::Left => model::Edge::Left,
            Edge::Right => model::Edge::Right,
            Edge::Top => model::Edge::Top,
            Edge::Bottom => model::Edge::Bottom,
        }
    }
}

/// Moves a pane from its tab to an edge of the pane `input` names, on the same checkout: the
/// split's tab is shown when `select` says; else the window stays where it was, and so does the
/// tab its checkout shows.
pub(crate) fn split(input: &PaneSplitInput, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let (project, branch, _) = select::pane(workspace, input.pane)?;
        let (moved_project, moved_branch, _) = select::pane(workspace, input.move_pane)?;
        if (moved_project, moved_branch) != (project, branch) {
            return Err(ControlError::invalid_input(
                "The pane moved must be on the same worktree as the pane split.",
            ));
        }
        let at = (input.pane, input.edge);
        place_beside(shell, input.move_pane, at, input.select, window, cx)?;
        info::place(shell, input.move_pane, cx)
    })
}

/// Puts `pane` at an edge of the pane `target`, on whose checkout it is: its tab shown when
/// `shown`; else the window stays where it was, and so does the tab the checkout shows.
pub(super) fn place_beside(
    shell: &mut Shell,
    pane: u64,
    (target, edge): (u64, Edge),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<(), ControlError> {
    let (project, branch, _) = select::pane(&shell.shared.read(cx).workspace, target)?;
    let by = shell.win;
    shell.shared.update(cx, |shared, cx| {
        let unit = (shared.workspace.unit_mut(project, branch))
            .ok_or_else(|| ControlError::not_found("The pane's worktree went away."))?;
        if unit.tab_with(pane).is_none() {
            return Err(ControlError::invalid_input(
                "That pane is open on another worktree, so it can't split this one.",
            ));
        }
        let showing = unit.shown_tab(by).map(|tab| tab.first().id);
        if !unit.move_pane(by, pane, target, edge.into()) {
            return Err(ControlError::invalid_input("A pane can't split itself."));
        }
        if !shown && let Some(at) = showing.and_then(|first| unit.tab_with(first)) {
            unit.show(by, at);
        }
        cx.notify();
        Ok(())
    })?;
    if shown {
        open::show_worktree(shell, (project, branch), window, cx);
    }
    cx.notify();
    Ok(())
}

/// Takes terminal `handle` out of `pane`, the terminal group holding it, into a tab of its own:
/// where it is then.
fn detach_terminal(pane: u64, handle: &Handle, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, _, cx| {
        let alone = shell.shared.update(cx, |shared, cx| {
            let (project, branch, _) = select::pane(&shared.workspace, pane)?;
            let terminal = TermRef {
                host: shared.workspace.projects[project].branches[branch].host,
                handle: handle.clone(),
            };
            let unit = shared.workspace.unit(project, branch);
            let group = unit.and_then(|unit| unit.pane(pane)?.terminal_group());
            if !group.is_some_and(|group| group.holds(&terminal)) {
                return Err(ControlError::invalid_input(
                    "That terminal isn't one of the pane's terminal group.",
                ));
            }
            let alone = shared.workspace.detach_terminal(&terminal);
            cx.notify();
            alone.ok_or_else(|| ControlError::not_found("The terminal's group went away."))
        })?;
        info::place(shell, alone, cx)
    })
}

/// Puts `pane`, a terminal of its own, back in its worktree's terminal group, which shows it, the
/// window staying where it was: where the group is.
pub(crate) fn attach(pane: u64, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, _, cx| {
        let group = shell.shared.update(cx, |shared, cx| {
            select::pane(&shared.workspace, pane)?;
            let group = shared.workspace.attach_terminal(pane).ok_or_else(|| {
                ControlError::invalid_input("Only a terminal of its own goes back in its group.")
            })?;
            cx.notify();
            Ok::<_, ControlError>(group)
        })?;
        info::place(shell, group, cx)
    })
}

/// Takes a pane out of its split into a tab of its own right after its tab, and shows it; a
/// tab's only pane stays where it is. With a terminal named, one of the pane's, a terminal group,
/// that terminal goes into a tab of its own instead, the window staying where it was.
pub(crate) fn detach(input: &PaneDetachInput, cx: &mut App) -> Result<PanePlace, ControlError> {
    let pane = input.pane;
    if let Some(terminal) = &input.terminal {
        return detach_terminal(pane, &Handle(terminal.clone()), cx);
    }
    try_update_shell(cx, |shell, _, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let (project, branch, at) = select::pane(&shared.workspace, pane)?;
            let unit = (shared.workspace.unit_mut(project, branch))
                .ok_or_else(|| ControlError::not_found("The pane's worktree went away."))?;
            if matches!(unit.tabs()[at], Tab::Split(_)) {
                unit.pane_to_tab(by, pane, at + 1);
                cx.notify();
            }
            Ok::<_, ControlError>(())
        })?;
        info::place(shell, pane, cx)
    })
}
