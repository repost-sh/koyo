//! What the daemon tells every session as it happens, on its `Watch` stream: a terminal's life
//! (opened, renamed, closed), what its program reported (title, cwd, bell, a notification),
//! what the daemon derived (status, exit) and who holds control.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::terminal::{
    Actor, Control, Exit, Handle, Pinned, Progress, Size, Status, TerminalRecord,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub handle: Handle,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Opened {
        terminal: Box<TerminalRecord>,
    },
    Renamed {
        name: String,
        title: Option<String>,
        labels: BTreeSet<String>,
    },
    Closed,
    /// The program's process started, again when `incarnation` is above 1.
    Spawned {
        pid: u32,
        incarnation: u32,
    },
    Exited {
        exit: Exit,
    },
    Title {
        title: String,
    },
    /// OSC 7: `outside_worktree` when the shell left the terminal's checkout.
    Cwd {
        cwd: PathBuf,
        outside_worktree: bool,
    },
    Status {
        status: Status,
        reason: String,
        progress: Option<Progress>,
    },
    Control {
        change: ControlChange,
        control: Control,
    },
    /// The terminal's one size changed, or the pin or view leading it changed, so other clients
    /// letterbox and the app's views lay the pinned grid out or offer to take control.
    Size {
        size: Size,
        pinned: Option<Pinned>,
        lead: Option<Actor>,
    },
    /// OSC 9 or 777: a program asks for attention.
    Notification {
        title: String,
        body: String,
    },
    Bell,
    /// A line went into one of the terminal's logs, which now ends at `end`.
    Logged {
        log: crate::log::LogKind,
        end: u64,
    },
}

/// What happened to control, for the log and the UI's toast.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum ControlChange {
    Claimed {
        by: Actor,
    },
    Released {
        by: Actor,
    },
    /// An agent took it from another, who is told.
    Taken {
        by: Actor,
        from: Actor,
        reason: Option<String>,
    },
    /// A person took it with Take control.
    HumanTook {
        by: Actor,
    },
    HumanReleased {
        by: Actor,
    },
    /// An agent's lease lapsed or its session ended.
    Expired {
        was: Actor,
    },
}
