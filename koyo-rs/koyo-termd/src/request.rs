//! What a session asks of the daemon, as the daemon's own code carries it from a call
//! (`service`) to where it's answered (`route`, the sessions): each request holds the reply its
//! call waits on, which takes the answer that call has and no other, once.

use std::collections::BTreeSet;
use std::sync::Arc;

use koyo_term_control::{
    AttachMode, Control, Diagnostics, Handle, LogFrom, LogKind, LogRead, OpenRequest, Pinned,
    ProtocolError, ScreenRead, Selector, SendRequest, Signal, Size, Status, StreamRead,
    TerminalRecord, TerminalSummary, Theme, WorktreeSummary,
};
use tokio::sync::oneshot;

use crate::connection::Client;
use crate::outbound::Lane;

/// Where the answer to a call of `client`'s goes, an answer of type `T` or why there is none.
/// Answering takes it; one dropped unanswered, as when the daemon or the terminal's thread
/// went first, tells the call it went unanswered.
pub struct Reply<T> {
    pub client: Arc<Client>,
    answer: oneshot::Sender<Result<T, ProtocolError>>,
}

impl<T> Reply<T> {
    /// The reply to a call of `client`'s, which waits on `answer`'s other end.
    pub fn new(client: Arc<Client>, answer: oneshot::Sender<Result<T, ProtocolError>>) -> Self {
        Reply { client, answer }
    }

    pub fn send(self, answer: Result<T, ProtocolError>) {
        let _ = self.answer.send(answer);
    }

    pub fn ok(self, answer: T) {
        self.send(Ok(answer));
    }

    pub fn err(self, error: ProtocolError) {
        self.send(Err(error));
    }
}

/// A terminal an open found or made, and whether it was there already.
pub struct Opened {
    pub terminal: TerminalRecord,
    pub existed: bool,
}

pub enum RequestBody {
    ListWorktrees(Reply<Vec<WorktreeSummary>>),
    /// Every terminal when `worktree` is `None`, of the statuses given when any are.
    ListTerminals {
        worktree: Option<Selector>,
        status: Option<Vec<Status>>,
        reply: Reply<Vec<TerminalSummary>>,
    },
    Open {
        open: OpenRequest,
        reply: Reply<Opened>,
    },
    /// Shows the terminal on the stream whose queue `lane` is: `Attached` first, then a
    /// snapshot (unless `since_offset` is still in the ring) and output from there on.
    Attach {
        handle: Handle,
        size: Option<Size>,
        mode: AttachMode,
        since_offset: Option<u64>,
        lane: Arc<Lane>,
        reply: Reply<()>,
    },
    /// Pins the terminal at `cells` for every viewer, or with `None` lets the clients' sizes
    /// decide again; the pin goes with the session. The terminal's size after, and the pin.
    Pin {
        handle: Handle,
        cells: Option<(u16, u16)>,
        reply: Reply<(Size, Option<Pinned>)>,
    },
    Rename {
        handle: Handle,
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
        reply: Reply<()>,
    },
    Signal {
        handle: Handle,
        signal: Signal,
        reply: Reply<()>,
    },
    /// Ends the process and forgets the terminal.
    Close {
        handle: Handle,
        reply: Reply<()>,
    },
    /// Take control: a person's claim takes the terminal from whoever holds it; an agent's
    /// `takeover` only displaces another agent.
    Claim {
        handle: Handle,
        takeover: bool,
        reason: Option<String>,
        reply: Reply<Control>,
    },
    /// Give control up: a person's release reopens the terminal to agents.
    Release {
        handle: Handle,
        reply: Reply<Control>,
    },
    /// Extend the session's lease without acting.
    Renew {
        handle: Handle,
        reply: Reply<Control>,
    },
    /// Writes as typing does, without attaching: how many bytes.
    Send {
        send: SendRequest,
        reply: Reply<u32>,
    },
    ReadScreen {
        handle: Handle,
        reply: Reply<ScreenRead>,
    },
    ReadStream {
        handle: Handle,
        since: Option<u64>,
        max_bytes: Option<u32>,
        reply: Reply<StreamRead>,
    },
    /// The session's theme, which the terminals it leads and those it opens tell their programs.
    Theme {
        theme: Theme,
        reply: Reply<()>,
    },
    ReadLog {
        handle: Handle,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
        reply: Reply<LogRead>,
    },
    /// A screenshot's PNG.
    ReadScreenshot {
        handle: Handle,
        path: String,
        reply: Reply<Vec<u8>>,
    },
    Diagnostics {
        log_bytes: u32,
        reply: Reply<Diagnostics>,
    },
    Shutdown(Reply<()>),
}
