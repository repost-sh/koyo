//! What the daemon tells every session as it happens, on its `Watch` stream: a terminal's life
//! (opened, closed), what its program reported (title, cwd), what the daemon derived (status,
//! exit) and who holds control.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::terminal::{Actor, Control, Exit, Pinned, Progress, Size, Status, TerminalRecord};
use crate::ulid::Handle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub handle: Handle,
    /// Where it is in the daemon's changes, after every event the daemon said before: the
    /// terminal's record says the version of the last it takes in (`TerminalRecord::version`),
    /// and a client that has the record applies only the events after.
    pub version: u64,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// The terminal was made, as it is then: the first event said of it.
    Opened {
        terminal: Box<TerminalRecord>,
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
    /// Its program set its title, or took it away (`None`).
    Title {
        title: Option<String>,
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
    /// The terminal's one size changed, or the pin it comes from, so other clients letterbox
    /// and the app's views lay the pinned grid out.
    Size {
        size: Size,
        pinned: Option<Pinned>,
    },
    /// A line went into one of the terminal's logs, which now ends at `end`.
    Logged {
        log: crate::log::LogKind,
        end: u64,
    },
}

impl TerminalRecord {
    /// Takes in what `event` of this terminal says, when it's after what the record is as of
    /// (`TerminalRecord::version`), as a client that keeps records follows the daemon: whether it
    /// was. That it opened carries the terminal whole; that it closed, or a log grew, changes
    /// nothing kept here.
    pub fn take_in(&mut self, event: &Event) -> bool {
        if event.version <= self.version {
            return false;
        }
        match &event.kind {
            EventKind::Opened { terminal } => *self = (**terminal).clone(),
            EventKind::Closed | EventKind::Logged { .. } => {}
            EventKind::Spawned { pid, incarnation } => {
                self.pid = Some(*pid);
                self.incarnation = *incarnation;
                self.exit = None;
            }
            EventKind::Exited { exit } => {
                self.pid = None;
                self.exit = Some(*exit);
            }
            EventKind::Title { title } => self.title.clone_from(title),
            EventKind::Cwd { cwd, .. } => self.cwd.clone_from(cwd),
            EventKind::Status {
                status,
                reason,
                progress,
            } => {
                self.status = *status;
                self.status_reason.clone_from(reason);
                self.progress = *progress;
            }
            EventKind::Control { control, .. } => self.control = control.clone(),
            EventKind::Size { size, pinned } => {
                self.size = *size;
                self.pinned.clone_from(pinned);
            }
        }
        self.version = event.version;
        true
    }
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
