//! Panes: split with a pane moved or a new one, given the keyboard, resized in their split,
//! taken out of their split into a tab of their own, and closed.

use gpui_kit::App;
use koyo_app_api::ControlError;
use koyo_app_api::ops::pane::{PaneResizeInput, PaneResizeOutput, PaneSplitInput, SplitSource};
use koyo_app_api::ops::shared::Edge;
use koyo_app_api::ops::shared::PanePlace;

use super::super::{Caller, policy};
use super::{Exec, info, open, select, try_update_shell};
use crate::model::{self, SPLIT_MIN, Tab};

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

/// Splits the pane `input` names with a pane at an edge: one moved from its tab on the same
/// checkout, or a new one of a kind, opened as `tab_open` would open it for `caller`, a page
/// at the viewport its call or the person's default says. The split's tab is
/// shown when `select` says, or as the person set what agents open to show; else the window
/// stays where it was, and so does the tab its checkout shows.
pub(crate) fn split(
    caller: &Caller,
    input: &PaneSplitInput,
    cx: &mut App,
) -> Result<Exec<PanePlace>, ControlError> {
    let missing = if let SplitSource::New(spec) = input.source()? {
        try_update_shell(cx, |shell, _, cx| {
            let (project, branch, _) = select::pane(&shell.shared.read(cx).workspace, input.pane)?;
            Ok(open::missing_terminal(shell, (project, branch), &spec, cx))
        })?
    } else {
        None
    };
    let (caller, input) = (caller.clone(), input.clone());
    Ok(open::with_terminal(missing, cx, move |cx| {
        split_now(&caller, &input, cx)
    }))
}

fn split_now(
    caller: &Caller,
    input: &PaneSplitInput,
    cx: &mut App,
) -> Result<PanePlace, ControlError> {
    let (source, target, side) = (input.source()?, input.pane, input.edge.into());
    let made_by = matches!(source, SplitSource::New(_)).then(|| caller.clone());
    let shown = policy::shows(input.select, cx);
    let pane = try_update_shell(cx, |shell, window, cx| {
        let (project, branch, _) = select::pane(&shell.shared.read(cx).workspace, target)?;
        match source {
            SplitSource::Move(moved) => {
                let (moved_project, moved_branch, _) =
                    select::pane(&shell.shared.read(cx).workspace, moved)?;
                if (moved_project, moved_branch) != (project, branch) {
                    return Err(ControlError::invalid_input(
                        "The pane moved must be on the same worktree as the pane split.",
                    ));
                }
                Ok(moved)
            }
            SplitSource::New(spec) => {
                let at = (project, branch);
                open::open_on(shell, caller, at, &spec, (false, shown), window, cx)
            }
        }
    })?;
    try_update_shell(cx, |shell, window, cx| {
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
            if !unit.move_pane(by, pane, target, side) {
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
        open::open_agents_page(shell, made_by.as_ref(), pane, window, cx);
        cx.notify();
        info::place(shell, pane, cx)
    })
}

/// Shows the tab holding a pane and gives the pane the keyboard.
pub(crate) fn focus(pane: u64, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        select::pane(&shell.shared.read(cx).workspace, pane)?;
        shell.focus_pane(pane, crate::keyboard::Intent::PaneFocus, window, cx);
        info::place(shell, pane, cx)
    })
}

/// Gives a pane `ratio` of the split directly holding it, within the least each side keeps.
pub(crate) fn resize(input: &PaneResizeInput, cx: &mut App) -> Result<PaneResizeOutput, ControlError> {
    if !(input.ratio > 0. && input.ratio < 1.) {
        return Err(ControlError::invalid_input(
            "`ratio` is a share of the split, between 0 and 1.",
        ));
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share between 0 and 1")]
    let ratio = (input.ratio as f32).clamp(SPLIT_MIN, 1. - SPLIT_MIN);
    try_update_shell(cx, |shell, _, cx| {
        shell.shared.update(cx, |shared, cx| {
            let at = select::pane(&shared.workspace, input.pane)?;
            let tab = (shared.workspace.tab_mut(at))
                .ok_or_else(|| ControlError::not_found("The pane's tab went away."))?;
            if !give(tab, input.pane, ratio) {
                return Err(ControlError::invalid_input(format!(
                    "Pane {} has its tab to itself, so no split holds it.",
                    input.pane
                )));
            }
            cx.notify();
            Ok(PaneResizeOutput {
                ratio: info::decimal(ratio),
            })
        })
    })
}

/// Gives pane `id` `ratio` of the split in `tab` directly holding it; false when none does.
fn give(tab: &mut Tab, id: u64, ratio: f32) -> bool {
    let Tab::Split(split) = tab else {
        return false;
    };
    let first = matches!(&split.first, Tab::Single(pane) if pane.id == id);
    let second = matches!(&split.second, Tab::Single(pane) if pane.id == id);
    if first || second {
        split.ratio = if first { ratio } else { 1. - ratio };
        return true;
    }
    give(&mut split.first, id, ratio) || give(&mut split.second, id, ratio)
}

/// Takes a pane out of its split into a tab of its own right after its tab, and shows it; a
/// tab's only pane stays where it is.
pub(crate) fn detach(pane: u64, cx: &mut App) -> Result<PanePlace, ControlError> {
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
