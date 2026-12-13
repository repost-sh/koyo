//! Tabs: listed with their panes' layout, the person's own pages, pinned and loose, listed
//! apart; opened of any kind, selected, moved in the strip, closed (refused over unsaved edits
//! or a chat at work unless they're discarded, which the person confirms) and reopened. Each on
//! the worktree or the pane its resolver found.

use koyo_app_control::ControlError;
use koyo_app_control::ops::shared::{Closed, PaneKind};
use koyo_app_control::ops::tab::{
    CloseInput, Place, TabListInput, TabMoveInput, TabOpenInput, TabSelectInput, TabTarget,
};
use serde_json::Value;

use super::super::confirm::Question;
use super::output;
use crate::control::seen::{Closing, Seen};

/// The tabs of the worktree `input` names, or of every worktree.
pub(crate) fn list(seen: &mut Seen, input: &TabListInput) -> Result<Value, ControlError> {
    let worktree = if input.all == Some(true) {
        None
    } else {
        Some(seen.worktree(input.worktree.as_deref(), None)?)
    };
    output(&seen.tabs(worktree.as_ref())?)
}

/// The tabs of every worktree, as `tab_list` with `all` answers them.
pub(crate) fn list_all(seen: &mut Seen) -> Result<Value, ControlError> {
    output(&seen.tabs(None)?)
}

/// Opens a tab of the kind `input` asks for on its worktree, as the New Tab menu would: shown
/// when `select` says, or as the person set what agents open to show, else out of sight; a
/// page at the viewport its call or the person's default for agents' pages says.
pub(crate) fn open(seen: &mut Seen, input: &TabOpenInput) -> Result<Value, ControlError> {
    let spec = input.spec();
    let shown = seen.shows(input.select);
    let beside = input.place == Some(Place::Beside);
    let worktree = seen.worktree(input.worktree.as_deref(), None)?;
    let pane = seen.open_on(&worktree, &spec, (beside, shown))?;
    if spec.kind == PaneKind::Browser {
        seen.agents_page_made(pane)?;
    }
    output(&seen.place(pane)?)
}

/// Shows the tab holding a pane, or the tab at an index of a worktree.
pub(crate) fn select(seen: &mut Seen, input: &TabSelectInput) -> Result<Value, ControlError> {
    let pane = match input.target()? {
        TabTarget::Pane(pane) => seen.pane(pane)?,
        TabTarget::Index { worktree, index } => {
            let worktree = seen.worktree(worktree.as_deref(), None)?;
            seen.tab_at(&worktree, index)?
        }
    };
    seen.select_tab(pane)?;
    output(&seen.place(pane)?)
}

/// Moves the tab holding a pane to an index of its strip, the last when past it, and shows it.
pub(crate) fn move_to(seen: &mut Seen, input: &TabMoveInput) -> Result<Value, ControlError> {
    let pane = seen.pane(input.pane)?;
    seen.move_tab(pane, usize::try_from(input.to).unwrap_or(usize::MAX))?;
    output(&seen.place(pane)?)
}

/// Closes the tab holding a pane, keeping it to reopen, or with `whole_tab` false takes just
/// the pane out of it, the tab with it when it's the only one; refused with
/// `unsaved_changes` when an editor closed has unsaved edits, and with `chat_at_work` when a
/// chat it stops is at work, unless they're discarded.
pub(crate) fn close(
    seen: &mut Seen,
    input: &CloseInput,
    whole_tab: bool,
) -> Result<Value, ControlError> {
    let pane = seen.pane(input.pane)?;
    let discarded = seen.close(pane, whole_tab, input.discards())?;
    output(&Closed {
        closed: true,
        discarded,
    })
}

/// What the person is asked before a close discards unsaved edits or stops chats at work: the
/// tab, or the pane, the files and the chats.
pub(crate) fn close_question(
    seen: &mut Seen,
    who: &str,
    input: &CloseInput,
    whole_tab: bool,
) -> Result<Question, ControlError> {
    let pane = seen.pane(input.pane)?;
    let Closing { title, files, chats } = seen.closing(pane, whole_tab)?;
    let what = if whole_tab { "tab" } else { "pane" };
    let (losing, said): (Vec<&str>, Vec<String>) = [
        (!files.is_empty()).then(|| {
            let said = format!("Unsaved edits in these files are lost: {}.", files.join(", "));
            ("discarding unsaved edits", said)
        }),
        (!chats.is_empty()).then(|| {
            let said = format!("These chats are working, and stop: {}.", chats.join(", "));
            ("stopping a chat that's working", said)
        }),
    ]
    .into_iter()
    .flatten()
    .unzip();
    let (losing, detail) = if said.is_empty() {
        (
            "discarding unsaved edits".to_owned(),
            "Nothing in it has unsaved edits, and no chat in it is working.".to_owned(),
        )
    } else {
        (losing.join(" and "), said.join(" "))
    };
    Ok(Question {
        message: format!("“{who}” wants to close the {what} “{title}”, {losing}"),
        detail: Some(detail),
        action: "Close",
    })
}

/// Opens the worktree's tab closed last again, on its checkout at its place, and shows it.
pub(crate) fn reopen(seen: &mut Seen) -> Result<Value, ControlError> {
    let closed = seen.closed()?;
    let pane = seen.reopen(&closed)?;
    output(&seen.place(pane)?)
}
