//! What the workspace service and every client of it agree on over a stream
//! (`docs/remote.md` 7.2): its protocol, the values it carries, and a blocking client. Nothing
//! here starts the service or knows its folder: that is `koyo-workspace-control`'s, which
//! builds on this.
//!
//! A connection carries JSON lines, one frame a line, each an object tagged by `type` with
//! camelCase fields (`protocol`). It opens with the client's hello, answered by the service's
//! welcome or, when the two speak different protocols, by which side is behind; then calls,
//! each answered by its result or its error, and the events of what it follows: the host's
//! projects, and a project's worktrees.

pub mod client;
pub mod model;
pub mod protocol;

pub use client::{Client, ClientError, Connector, Notice};
pub use model::{
    Added, Bases, Created, Facts, Followed, Head, Inspected, Key, Listing, Loss, Prefix, Project,
    Projects, Ref, Removed, Start, Terminal, Worktree, WorktreeId,
};
pub use protocol::{
    ClientFrame, Code, DAEMON_VERSION, Failure, Hello, PROTOCOL, Request, ServerFrame, Welcome,
};
