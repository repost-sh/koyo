//! What the workspace service and every client of it agree on over a stream
//! (`docs/remote.md` 7.2): its protocol, the values it carries, and a blocking client. Nothing
//! here starts the service or knows its folder: that is `koyo-workspace-control`'s, which
//! builds on this.
//!
//! A connection carries JSON lines, one frame a line, each an object tagged by `type` with
//! camelCase fields (`protocol`). It opens with the client's hello, answered by the service's
//! welcome or, when the two speak different protocols, by which side is behind; then calls,
//! each answered by its result or its error, and the events of what it follows: the host's
//! projects, and a project's worktrees, each with its move as it stands. A move between hosts is
//! asked, started and followed here too (`moves`), worded as the person reads it (`words`), and
//! the pool's one list of a project's worktrees, each on the host its current copy is on
//! (`current`). Cloud on the host, whether it's ready for worktrees in containers, is said and
//! followed here too (`cloud`), how a worktree's container stands (`container`), and a project's
//! environment as an agent sets it up, followed and saved (`environment`), and how a step of a
//! container's making or of a save goes as it's under way (`pace`).

pub mod client;
pub mod cloud;
pub mod container;
pub mod current;
pub mod environment;
pub mod model;
pub mod moves;
pub mod pace;
pub mod protocol;
pub mod words;

pub use client::{Client, ClientError, Connector, Notice, greet};
pub use cloud::{Check, Cloud, Pool, Readiness, Step, Unready};
pub use container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
pub use environment::{
    ComposeService, Dependency, ENVIRONMENT_BRANCH, Environment, FollowedEnvironment, KoyoYml, Nix,
    Package, Part, Save, SaveFailure, SaveStep, Setting, Written,
};
pub use model::{
    Added, Bases, Created, CreatedIn, Facts, Followed, Head, Identity, Inspected, Key, Listing,
    Loss, Offered, Prefix, Project, Projects, Ref, Removed, Sending, Signature, Start, Terminal,
    Worktree, WorktreeId,
};
pub use moves::{
    Arriving, Asked, Checked, Coming, Copies, Destination, FetchId, Going, MoveId, MoveState,
    Moving, OfferedFile, Operation, Reason, Reception, Sent, Settled, Started,
};
pub use pace::{Count, Pace};
pub use protocol::{
    ClientFrame, Code, DAEMON_VERSION, Failure, Hello, PROTOCOL, Request, ServerFrame, Welcome,
};
