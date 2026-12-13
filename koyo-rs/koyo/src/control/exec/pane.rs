//! Panes: split with a pane moved or a new one, given the keyboard, resized in their split,
//! taken out of their split into a tab of their own, and closed. Each on the pane its resolver
//! found.

use koyo_app_control::ControlError;
use koyo_app_control::ops::pane::{PaneResizeInput, PaneResizeOutput, PaneSplitInput, SplitSource};
use koyo_app_control::ops::shared::Edge;
use serde_json::Value;

use super::output;
use crate::control::seen::{Seen, info};
use crate::model::{self, SPLIT_MIN};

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
/// checkout, or a new one of a kind, opened as `tab_open` would open it, a page at the viewport
/// its call or the person's default says. The split's tab is shown when `select` says, or as
/// the person set what agents open to show; else the window stays where it was, and so does
/// the tab its checkout shows.
pub(crate) fn split(seen: &mut Seen, input: &PaneSplitInput) -> Result<Value, ControlError> {
    let (source, side) = (input.source()?, input.edge.into());
    let shown = seen.shows(input.select);
    let target = seen.pane(input.pane)?;
    let (pane, made) = match source {
        SplitSource::Move(moved) => {
            let moved = seen.pane(moved)?;
            if seen.pane_worktree(moved)? != seen.pane_worktree(target)? {
                return Err(ControlError::invalid_input(
                    "The pane moved must be on the same worktree as the pane split.",
                ));
            }
            (moved, false)
        }
        SplitSource::New(spec) => {
            let worktree = seen.pane_worktree(target)?;
            (seen.open_on(&worktree, &spec, (false, shown))?, true)
        }
    };
    seen.split((target, pane), side, (shown, made))?;
    output(&seen.place(pane)?)
}

/// Shows the tab holding a pane and gives the pane the keyboard.
pub(crate) fn focus(seen: &mut Seen, pane: u64) -> Result<Value, ControlError> {
    let pane = seen.pane(pane)?;
    seen.focus(pane)?;
    output(&seen.place(pane)?)
}

/// Gives a pane `ratio` of the split directly holding it, within the least each side keeps.
pub(crate) fn resize(seen: &mut Seen, input: &PaneResizeInput) -> Result<Value, ControlError> {
    if !(input.ratio > 0. && input.ratio < 1.) {
        return Err(ControlError::invalid_input(
            "`ratio` is a share of the split, between 0 and 1.",
        ));
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share between 0 and 1")]
    let ratio = (input.ratio as f32).clamp(SPLIT_MIN, 1. - SPLIT_MIN);
    let pane = seen.pane(input.pane)?;
    seen.resize(pane, ratio)?;
    output(&PaneResizeOutput {
        pane: input.pane,
        ratio: info::decimal(ratio),
    })
}

/// Takes a pane out of its split into a tab of its own right after its tab, and shows it; a
/// tab's only pane stays where it is.
pub(crate) fn detach(seen: &mut Seen, pane: u64) -> Result<Value, ControlError> {
    let pane = seen.pane(pane)?;
    seen.detach(pane)?;
    output(&seen.place(pane)?)
}
