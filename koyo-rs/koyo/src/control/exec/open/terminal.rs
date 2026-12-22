//! The terminals app control shows (`tab_open`): each one its daemon runs already, by its handle,
//! in the checkout's terminal group, or in a pane of its own to be placed in a split. An agent
//! opens a new one with `terminal_open`, of the daemon itself, so it's the agent's and never
//! taken for the person's.

use std::sync::Arc;

use gpui_kit::{App, AsyncApp, Context};
use koyo_app_api::ControlError;
use koyo_app_api::ops::shared::{OpenKind, PaneSpec};
use koyo_term::TermClient;
use koyo_term_control::Handle;

use super::check;
use crate::model::TermRef;
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::terminals::Goes;

/// Where a pane opened by app control goes: in a tab of its own after the last, or after the one
/// shown, or into a split, which places it after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    Tab,
    Beside,
    Split,
}

/// Shows the terminal `spec` names on the selected checkout, at `seat`, as [`open`] does: one
/// `seat.host`'s daemon runs. It's in the checkout's terminal group, but in a pane of its own when it's
/// `placed` in a split, taken out of its group then, the split showing it once it's placed. The
/// pane holding it.
pub(super) fn terminal(
    shell: &mut Shell,
    seat: &Seat,
    spec: &PaneSpec,
    (placed, shown): (Placed, bool),
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let goes = if placed == Placed::Split {
        (Goes::Alone, false)
    } else {
        (Goes::ToGroup, shown)
    };
    let by = shell.win;
    let revealed = (spec.terminal.as_ref()).and_then(|named| {
        let terminal = TermRef {
            host: seat.host,
            handle: Handle(named.clone()),
        };
        (shell.shared).update(cx, |shared, cx| shared.reveal_terminal(by, &terminal, goes, cx))
    });
    let pane = revealed.ok_or_else(|| {
        let named = spec.terminal.as_deref().unwrap_or_default();
        ControlError::not_found(format!("Koyo runs no terminal {named}; terminal_list lists them."))
    })?;
    if goes.1 {
        shell.keys_to_shown_tab(cx);
    }
    Ok(pane)
}

/// A terminal a call names that the window hasn't heard of yet, its `Opened` event still to
/// come or its daemon not followed: its host, its handle, and its daemon to ask.
pub(crate) struct Unheard(HostId, Handle, Arc<TermClient>);

/// The terminal `spec` names on the worktree at `at`, when the window hasn't heard of it. None
/// for any other pane, and for a terminal it knows; a spec its kind refuses is refused.
pub(crate) fn unheard(
    shell: &Shell,
    at: (usize, usize),
    spec: &PaneSpec,
    cx: &App,
) -> Result<Option<Unheard>, ControlError> {
    if spec.kind != OpenKind::Terminal {
        return Ok(None);
    }
    check(spec)?;
    let named = spec.terminal.clone().ok_or_else(|| {
        ControlError::invalid_input(
            "A terminal's tab takes the `terminal`'s handle; terminal_open opens a new one.",
        )
    })?;
    let handle = Handle(named);
    let shared = shell.shared.read(cx);
    let host = shared.workspace.projects[at.0].branches[at.1].host;
    if shared.terminals.state(&host, &handle).is_some() {
        return Ok(None);
    }
    Ok((shared.terminals.client(&host)).map(|client| Unheard(host, handle, client)))
}

/// Asks `unheard`'s daemon for it, off the main thread, and teaches the window about it, so its
/// pane shows it whether or not its `Opened` event has come.
pub(crate) async fn hear(
    Unheard(host, handle, client): Unheard,
    cx: &mut AsyncApp,
) -> Result<(), ControlError> {
    let asking = async move { client.connection_now()?.get_terminal(&handle) };
    let found = (cx.background_executor().spawn(asking).await)
        .map_err(|error| ControlError::not_found(error.to_string()))?;
    if found.closed_ms.is_some() {
        let handle = &found.summary.record.handle;
        return Err(ControlError::not_found(format!("{handle} was closed.")));
    }
    cx.update(|cx| {
        super::super::update_shell(cx, |shell, _, cx| {
            (shell.shared).update(cx, |shared, cx| {
                shared.terminal_heard(host, &found.summary.record, cx);
            });
        })
    })
}
