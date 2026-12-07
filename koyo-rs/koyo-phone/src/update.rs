//! What the phone hands the app as it changes: its state (`state`), a host's lists followed,
//! an open thread as it is now, and an attached terminal's screen. Plain data that serializes,
//! so it crosses a C boundary as JSON, a screen as its packed bytes.

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::model::{Beside, Item, Run, Thread, ThreadSummary};
use koyo_agent_wire::protocol::requests::Request;
use koyo_agent_wire::replica::Replica;
use koyo_agent_wire::timeline::{self, Row, WorkFold};
use koyo_gateway_wire::DeviceId;
use koyo_term_wire::{Handle, TerminalSummary};
use koyo_workspace_wire::{Followed, Project};
use serde::{Deserialize, Serialize};

use crate::said::{Words, said};
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Update {
    State(State),
    /// `host`'s projects, followed since `Request::Projects`, as they are now: one was added or
    /// removed there, by any device.
    Projects {
        host: DeviceId,
        projects: Vec<Project>,
    },
    /// A project followed on `host` (`Request::Follow`) has other worktrees now.
    Worktrees {
        host: DeviceId,
        followed: Followed,
    },
    /// `host`'s threads, watched since `Request::Threads`, as they are now.
    Threads {
        host: DeviceId,
        threads: Vec<ThreadSummary>,
    },
    /// `host`'s terminals, followed since `Request::Terminals`, as they are now.
    Terminals {
        host: DeviceId,
        terminals: Vec<TerminalSummary>,
    },
    /// A thread open on `host` (`Request::OpenThread`), as it is now.
    Thread {
        host: DeviceId,
        thread: Box<ThreadView>,
    },
    /// A terminal attached on `host` lost its connection, and takes no keys until it's attached
    /// again (`attached` false), or was attached again (`attached` true).
    TerminalLink {
        host: DeviceId,
        terminal: Handle,
        attached: bool,
    },
    /// A terminal attached on `host` was closed there, by another device or this one, or while
    /// this phone was away: it's let go, and its screen leaves (D13).
    TerminalClosed {
        host: DeviceId,
        terminal: Handle,
    },
    /// A terminal attached on `host` (`Request::Attach`) shows a new screen: the engine's frame,
    /// packed (`packed`). Sent only when the screen changed, at most once a display refresh.
    Frame {
        host: DeviceId,
        terminal: Handle,
        packed: Vec<u8>,
    },
}

/// An open thread as the phone shows it: what it holds, and its rows (`docs/chat.md` 5.3), which
/// name the runs, items and requests by their places here, each with what it says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadView {
    pub id: ThreadId,
    pub thread: Thread,
    pub beside: Beside,
    pub runs: Vec<Run>,
    pub items: Vec<Item>,
    pub requests: Vec<Request>,
    pub rows: Vec<Shown>,
}

/// A row of an open thread, and what it says as the Mac's timeline says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    #[serde(flatten)]
    pub row: Row,
    pub words: Words,
}

impl ThreadView {
    /// `replica` as it is now, each settled run's work folded behind its line, and an item of
    /// work alone in a row only when it shows more than its line, as the app has it.
    pub fn of(replica: &Replica) -> ThreadView {
        let opened = timeline::rows(replica, |_| WorkFold::Open, |_| false);
        let rows = (timeline::rows(replica, |_| WorkFold::Closed, |_| false).into_iter())
            .map(|row| Shown {
                words: said(&row, replica, &opened),
                row,
            })
            .collect();
        ThreadView {
            id: replica.thread.id.clone(),
            thread: replica.thread.clone(),
            beside: replica.beside,
            runs: replica.runs.clone(),
            items: replica.items.clone(),
            requests: replica.requests.clone(),
            rows,
        }
    }
}
