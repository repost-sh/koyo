//! What a session asks of the daemon, as the daemon's own code carries it from a call
//! (`service`) to where it's answered (`route`, the sessions): each request holds the reply its
//! call waits on, which takes the answer that call has and no other, once.

use std::sync::Arc;

use koyo_term_control::{
    AttachOptions, CloseAfterExit, Control, FoundTerminal, Handle, LogFrom, LogKind, LogRead,
    OpenRequest, Pinned, Program, ProtocolError, ScreenRead, Selector, SendRequest, Size,
    StreamRead, TerminalRecord, TerminalSummary, Theme, WaitRequest, Waited,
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

    /// Whether the call still waits for its answer: not once its client gave up on it or went.
    pub fn is_awaited(&self) -> bool {
        !self.answer.is_closed()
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

pub enum RequestBody {
    /// Every terminal when `worktree` is `None`.
    ListTerminals {
        worktree: Option<Selector>,
        reply: Reply<Vec<TerminalSummary>>,
    },
    /// The terminal `handle`: open, or closed a moment ago and still kept.
    GetTerminal {
        handle: Handle,
        reply: Reply<FoundTerminal>,
    },
    /// Makes a terminal, or finds the chat's or the process's terminal it asks for.
    Open {
        open: OpenRequest,
        reply: Reply<TerminalRecord>,
    },
    /// Runs the terminal again once its program ended, `program` from now on when one is given,
    /// closed `close_after_exit` once it ends again.
    Respawn {
        handle: Handle,
        program: Option<Program>,
        close_after_exit: CloseAfterExit,
        reply: Reply<TerminalRecord>,
    },
    /// Shows the terminal on the stream whose queue `lane` is: `Attached` first, then a
    /// snapshot (unless `since` is still in the ring) and output from there on.
    Attach {
        handle: Handle,
        options: AttachOptions,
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
    /// Answers once the terminal is as `wait` asks, or its time ran out.
    Wait {
        wait: WaitRequest,
        reply: Reply<Waited>,
    },
    /// Ends the process and closes the terminal, which is kept to read for a while.
    Close {
        handle: Handle,
        reply: Reply<()>,
    },
    /// Take control: a person's claim takes the terminal from whoever holds it; an agent's is
    /// refused while anyone else holds it.
    Claim {
        handle: Handle,
        reply: Reply<Control>,
    },
    /// Give control up: a person's release reopens the terminal to agents.
    Release {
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
    Shutdown(Reply<()>),
}
