//! What the workspace service and every client of it agree on: the values it carries, their form
//! on the wire (`convert`, to and from `proto/koyo/workspace/v1`, whose comments are the
//! reference for each call), a blocking client over one connection (`client`), and the session
//! the app and the phone keep with a host's service, which connects again once a connection
//! ended and tells what it follows as it changes (`session`). Nothing here starts the service or
//! knows its folder: that is `koyo-workspace-control`'s, which builds on this.
//!
//! The host's projects and a project's worktrees, each with its move as it stands, are listed
//! and followed here (`model`). A move between hosts is asked, started and followed here too
//! (`moves`), worded as the person reads it (`words`), and the pool's one list of a project's
//! worktrees, each on the host its current copy is on (`current`). Cloud on the host, whether
//! it's ready for worktrees in containers, is said and followed here too (`cloud`), how a
//! worktree's container stands (`container`), and a project's environment as an agent sets it
//! up, followed and saved (`environment`), and how a step of a container's making or of a save
//! goes as it's under way (`pace`). What a worktree's checkout changed and how its branch stands
//! are followed here too (`checkout`). Why a call failed is `failure`. New Worktree's choices and
//! sentences, the Mac's and the phone's alike, are `new_worktree`'s.

pub mod checkout;
pub mod client;
pub mod cloud;
pub mod container;
pub mod convert;
pub mod current;
pub mod editor;
pub mod environment;
pub mod failure;
pub mod model;
pub mod moves;
pub mod new_worktree;
pub mod pace;
pub mod session;
pub mod words;

pub use checkout::{
    Branch, Checkout, CheckoutNow, Next, PullRequest, PullRequestState, Standing,
};
pub use client::{Client, ClientError, Following, Pack};
pub use cloud::{Check, Cloud, Pool, Readiness, Step, Unready};
pub use editor::{EditorDown, EditorShow, EditorState};
pub use container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
pub use environment::{
    ComposeService, Dependency, ENVIRONMENT_BRANCH, Environment, KoyoYml, Nix, Package, Part, Save,
    SaveFailure, SaveStep, Setting, Written,
};
pub use failure::{Code, Failure};
pub use model::{
    Added, Bases, CreatedIn, Facts, Head, Identity, Inspected, Key, Listing, Loss, Offered,
    Prefix, Project, Projects, Ref, Removed, Sending, Signature, Start, Terminal, Worktree,
    WorktreeId,
};
pub use moves::{
    Arriving, Asked, Checked, Coming, Copies, Destination, FetchId, Going, MoveId, MoveState,
    Moving, OfferedFile, Operation, Reason, Reception, Sent, Settled,
};
pub use pace::{Count, Pace};
pub use session::{Followed, FollowedEnvironment, Notice, Session};

/// The service's build, which it writes beside its socket before it listens
/// (`koyo_daemon::claim`): the app has its own service of another build replaced by its own
/// (`koyo_workspace_control::OwnWorkspace`); a host's is the host's. Any change to what the service
/// runs bumps it (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 67;
