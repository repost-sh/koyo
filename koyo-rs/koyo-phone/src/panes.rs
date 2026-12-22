//! What the phone changes of a Mac's layout, through the Mac's gateway (`koyo.app.v1`), as the
//! person on the phone does it: a pane split beside another, showing a terminal or a chat the
//! phone made already with the host's own services, so the session is there whether a Mac shows
//! it or not; a pane or a tab closed, and what a close took brought back where it was; a tab
//! moved; a terminal of its own put back in its worktree's terminal group, and one of the group
//! taken out into a tab of its own. Each is the Mac's own operation, which every follower of the
//! layout then sees. None of them moves the Mac's focus or what its window shows, and the Mac asks
//! no one: the phone asked its person.

use std::path::Path;
use std::sync::Arc;

use koyo_chat_api::ids::ThreadId;
use koyo_app_api::ops::pane::{PaneAttach, PaneClose, PaneDetach, PaneDetachInput, PaneInput};
use koyo_app_api::ops::shared::{Closed, Edge, OpenKind, PaneId, PanePlace};
use koyo_app_api::ops::tab::{
    CloseInput, SplitAt, TabClose, TabMove, TabMoveInput, TabOpen, TabOpenInput, TabReopen,
    TabReopenInput,
};
use koyo_app_api::rpc::Rpc;
use koyo_pool_api::DeviceId;
use koyo_term_api::Handle;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::request::Answer;
use crate::shared::Shared;

/// What the phone does to a Mac's layout (`Request::Pane`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneAct {
    /// Splits `pane` at `edge`, the new pane showing `with`, a terminal or a chat the phone made
    /// already: answered with where the new pane is.
    Split {
        pane: PaneId,
        edge: Edge,
        with: PaneWith,
    },
    /// Closes `pane`; one that would stop a chat at work is refused, with the chats, unless
    /// `discard`, once the phone's person said so. Answered with what `Reopen` takes to bring it
    /// back.
    Close { pane: PaneId, discard: bool },
    /// Closes the tab of `pane`, as `Close` closes a pane.
    CloseTab { pane: PaneId, discard: bool },
    /// Brings back what the close `closed` (a close's `reopen`) took, where it was: answered with
    /// where it is.
    Reopen { closed: u64 },
    /// Moves the tab of `pane` to the place `to`, from 0, past the end last: answered with where
    /// it is.
    MoveTab { pane: PaneId, to: u32 },
    /// Puts `pane`, a terminal of its own, back in its worktree's terminal group: answered with
    /// where the group is.
    Attach { pane: PaneId },
    /// Takes the terminal `terminal` out of `pane`, the terminal group that holds it, into a tab
    /// of its own right after the group's: answered with where it is.
    Detach { pane: PaneId, terminal: Handle },
}

/// What a new pane shows: a terminal or a chat the phone made already on the worktree's host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneWith {
    /// A terminal, by its handle.
    Terminal(Handle),
    /// A chat, by its thread's id.
    Chat(ThreadId),
}

/// Does `act` to the layout of the Mac `host`.
pub fn act(shared: &Arc<Shared>, host: DeviceId, act: PaneAct) -> Result<Answer, PhoneError> {
    match act {
        PaneAct::Split { pane, edge, with } => split(shared, host, pane, edge, with).map(Answer::Pane),
        PaneAct::Close { pane, discard } => close(shared, host, pane, discard, false).map(Answer::Closed),
        PaneAct::CloseTab { pane, discard } => {
            close(shared, host, pane, discard, true).map(Answer::Closed)
        }
        PaneAct::Reopen { closed } => reopen(shared, host, closed).map(Answer::Pane),
        PaneAct::MoveTab { pane, to } => move_tab(shared, host, pane, to).map(Answer::Pane),
        PaneAct::Attach { pane } => attach(shared, host, pane).map(Answer::Pane),
        PaneAct::Detach { pane, terminal } => {
            detach(shared, host, pane, terminal).map(Answer::Pane)
        }
    }
}

/// Splits `pane` of the Mac `host`'s layout at `edge`, the new pane showing `with`: where it is.
fn split(
    shared: &Arc<Shared>,
    host: DeviceId,
    pane: PaneId,
    edge: Edge,
    with: PaneWith,
) -> Result<PanePlace, PhoneError> {
    let (kind, terminal, chat) = match with {
        PaneWith::Terminal(handle) => (OpenKind::Terminal, Some(handle.0), None),
        PaneWith::Chat(thread) => (OpenKind::Chat, None, Some(thread.0)),
    };
    let input = TabOpenInput {
        terminal,
        chat,
        split: Some(SplitAt { pane, edge }),
        ..opening(kind)
    };
    call::<TabOpen>(shared, host, input)
}

/// Closes `pane` of the Mac `host`'s layout, or, with `tab`, the tab it's in; one that would
/// stop a chat at work only when `discard`, as the phone's person said. What it closed, which
/// [`reopen`] brings back.
fn close(
    shared: &Arc<Shared>,
    host: DeviceId,
    pane: PaneId,
    discard: bool,
    tab: bool,
) -> Result<Closed, PhoneError> {
    let input = CloseInput {
        pane,
        discard: discard.then_some(true),
    };
    if tab {
        call::<TabClose>(shared, host, input)
    } else {
        call::<PaneClose>(shared, host, input)
    }
}

/// Brings back what the close `closed` of the Mac `host`'s layout took, where it was: where it
/// is now.
fn reopen(shared: &Arc<Shared>, host: DeviceId, closed: u64) -> Result<PanePlace, PhoneError> {
    let input = TabReopenInput {
        closed: Some(closed),
    };
    call::<TabReopen>(shared, host, input)
}

/// Moves the tab of `pane` of the Mac `host`'s layout to the place `to`, from 0: where it is.
fn move_tab(
    shared: &Arc<Shared>,
    host: DeviceId,
    pane: PaneId,
    to: u32,
) -> Result<PanePlace, PhoneError> {
    call::<TabMove>(shared, host, TabMoveInput { pane, to })
}

/// Puts `pane` of the Mac `host`'s layout, a terminal of its own, back in its worktree's
/// terminal group: where the group is.
fn attach(shared: &Arc<Shared>, host: DeviceId, pane: PaneId) -> Result<PanePlace, PhoneError> {
    call::<PaneAttach>(shared, host, PaneInput { pane })
}

/// Takes the terminal `terminal` out of `pane` of the Mac `host`'s layout, the terminal group that
/// holds it, into a tab of its own right after the group's: where it is.
fn detach(
    shared: &Arc<Shared>,
    host: DeviceId,
    pane: PaneId,
    terminal: Handle,
) -> Result<PanePlace, PhoneError> {
    let input = PaneDetachInput {
        pane,
        terminal: Some(terminal.0),
    };
    call::<PaneDetach>(shared, host, input)
}

/// Best-effort asks the Mac `host`'s app to reveal `handle` in a tab of `worktree` out of sight,
/// without moving the Mac's focus.
pub fn reveal_terminal(shared: &Arc<Shared>, host: DeviceId, worktree: &Path, handle: &Handle) {
    let input = TabOpenInput {
        worktree: Some(worktree.display().to_string()),
        terminal: Some(handle.0.clone()),
        ..opening(OpenKind::Terminal)
    };
    let _ = call::<TabOpen>(shared, host, input);
}

/// What opens a pane of `kind` out of the Mac's sight, the rest of it still to say.
fn opening(kind: OpenKind) -> TabOpenInput {
    TabOpenInput {
        worktree: None,
        kind,
        url: None,
        viewport: None,
        file: None,
        line: None,
        column: None,
        terminal: None,
        chat: None,
        place: None,
        split: None,
        select: false,
    }
}

/// Calls `Op` with `input` on the Mac `host`'s app.
fn call<Op: Rpc>(
    shared: &Arc<Shared>,
    host: DeviceId,
    input: Op::Input,
) -> Result<Op::Output, PhoneError> {
    let client = shared.app(host)?;
    shared.on_app(host, client.call::<Op>(input, None))
}
