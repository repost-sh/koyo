//! How the catalog's answers look to agents: camelCase, times in
//! Unix milliseconds, actors as `{ kind, id, label }`.

use serde_json::{Value, json};

use crate::{Actor, Control, Controller, Exit, Pinned, TerminalRecord};

/// A terminal as a list shows it, `preview` its last line that isn't blank.
pub fn record(record: &TerminalRecord, preview: &str) -> Value {
    json!({
        "terminal": record.handle,
        "title": record.display_title(),
        "worktree": record.worktree.as_ref().map(|worktree| json!({
            "path": worktree.path,
            "branch": worktree.branch,
            "project": worktree.repo_main,
        })),
        "cwd": record.cwd,
        "outsideWorktree": record.outside_worktree(),
        "command": record.command,
        "status": record.status,
        "statusReason": record.status_reason,
        "exit": record.exit.as_ref().map(exit),
        "lastExit": record.last_exit,
        "controller": record.control.holder.as_ref().map(Controller::actor),
        "attachedClients": record.attached_clients,
        "lastOutputAt": record.last_output_ms,
        "createdAt": record.created_ms,
        "createdBy": record.created_by,
        "pinned": record.pinned.as_ref().map(pinned),
        "chat": record.chat,
        "preview": preview,
    })
}

/// How a terminal's program ended: its exit code, or the signal that ended it, and when.
/// `lastExit` beside it is another thing, the exit code of the last command its shell ran, as
/// the shell's integration tells it.
pub fn exit(exit: &Exit) -> Value {
    json!({ "code": exit.code, "signal": exit.signal, "endedMs": exit.ended_ms })
}

/// How a terminal's program ended, in a few words.
pub fn ended(exit: &Exit) -> String {
    match (exit.code, exit.signal) {
        (Some(code), _) => format!("exited {code}"),
        (None, Some(signal)) => format!("killed by signal {signal}"),
        (None, None) => "ended".to_owned(),
    }
}

/// A pinned size and who pinned it.
pub fn pinned(pinned: &Pinned) -> Value {
    json!({ "cols": pinned.cols, "rows": pinned.rows, "by": pinned.by })
}

/// `ControlState`: who holds the terminal, and whether it's `me`.
pub fn control(control: &Control, me: &Actor) -> Value {
    let holder = control.holder.as_ref().map(|holder| match holder {
        Controller::Human { actor, since_ms } => json!({
            "kind": "human",
            "id": actor.id,
            "label": actor.label,
            "since": since_ms,
        }),
        Controller::Agent {
            actor,
            since_ms,
            lease_until_ms,
        } => json!({
            "kind": "agent",
            "id": actor.id,
            "label": actor.label,
            "since": since_ms,
            "leaseUntil": lease_until_ms,
        }),
    });
    let you_hold = (control.holder.as_ref()).is_some_and(|holder| holder.actor().id == me.id);
    json!({
        "holder": holder,
        "youHold": you_hold,
    })
}
