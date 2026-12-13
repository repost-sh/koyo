//! What the terminal daemon and every client of it agree on over a stream, however it reaches
//! the daemon: the wire protocol's frames and messages, the terminal records they carry,
//! worktree selectors, the operation catalog the MCP tools and the app's own calls are
//! generated from, and the client's connection. Nothing here starts a daemon or knows its
//! folder: that is `koyo-term-control`'s, which builds on this. See `docs/terminals.md`.

pub mod catalog;
pub mod client;
pub mod contained;
pub mod event;
pub mod exec;
pub mod framing;
pub mod log;
pub mod message;
pub mod protocol;
pub mod reach;
pub mod terminal;
pub mod theme;
pub mod ulid;

pub use client::{ClientError, Connection};
pub use contained::{HELD_TERMINALS, held_terminals_full};
pub use event::{ControlChange, Event, EventKind};
pub use framing::{
    Decoder, Frame, FrameError, FrameKind, HEADER_LEN, Input, Lagging, MAX_PAYLOAD, Output, Paste,
    SnapshotChunk,
};
pub use log::{
    ActivityEntry, CommandRecord, HumanInput, KEPT_OUTPUT_BYTES, LogKind, LogRead, ScreenshotEntry,
};
pub use message::Message;
pub use protocol::{
    Account, AttachMode, Auth, ClientInfo, ClientKind, DAEMON_VERSION, Diagnostics, ErrorCode,
    ErrorDetails, HANDSHAKE_LIMIT, Hello, HelloHead, IfExists, LogFrom, Naming, OpenRequest,
    Outcome, PROTOCOL, Place, Program, ProtocolError, Request, RequestBody, Response, ResponseBody,
    ScreenCursor, ScreenRead, SendRequest, Signal, Speaks, Welcome, WorktreeSummary,
};
pub use reach::ProgramReach;
pub use terminal::{
    Actor, ActorKind, CliChat, Control, Controller, Exit, Handle, NameFrom, PIN_CELLS, Pinned,
    Progress, Selector, Size, Status, TerminalRecord, TerminalSummary, WorktreeRef,
    clamp_pin_cells, pin_cells_error, worktree_root,
};
pub use theme::Theme;
pub use ulid::now_ms;
