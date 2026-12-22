//! What the terminal daemon and every client of it agree on, however it reaches the daemon: the
//! terminal records they speak of, worktree selectors, the operation catalog the MCP tools and
//! the app's own calls are generated from, their form on the wire (`convert`, to and from
//! `proto/koyo/term/v1`), and a client's session (`client`). Nothing here starts a daemon or
//! knows its folder: that is `koyo-term-control`'s, which builds on this.

pub mod catalog;
pub mod client;
pub mod convert;
pub mod event;
pub mod exec;
pub mod log;
pub mod protocol;
pub mod reach;
pub mod terminal;
pub mod theme;
pub mod title;
pub mod ulid;

pub use client::{ClientError, Connection};
pub use event::{ControlChange, Event, EventKind};
pub use log::{ActivityEntry, CommandRecord, HumanInput, KEPT_OUTPUT_BYTES, LogKind, LogRead};
pub use protocol::{
    Account, AttachOptions, ClientKind, DAEMON_VERSION, ErrorCode, ErrorDetails, FoundTerminal,
    Hello, LogFrom, OLDEST_DAEMON, OpenRequest, Place, Program, ProtocolError, ScreenCursor,
    ScreenMatch, ScreenRead, SendRequest, StreamRead, WaitRequest, Waited, Welcome,
};
pub use reach::ProgramReach;
pub use terminal::{
    Actor, ActorKind, CliChat, CloseAfterExit, Control, Controller, Exit, PIN_CELLS, Pinned,
    Progress, Selector, Size, Status, TerminalRecord, TerminalSummary, WorktreeRef,
    clamp_pin_cells, pin_cells_error, worktree_root,
};
pub use theme::{Colors, Theme};
pub use title::{display_title, titled};
pub use ulid::{Handle, now_ms};
