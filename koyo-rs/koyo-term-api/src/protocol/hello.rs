//! A session: who a client is as it opens one (`Hello`, the `Watch` call's request), and the
//! session the daemon made (`Welcome`). What the daemon speaks is the schema's,
//! `proto/koyo/term/v1`; a call it lacks answers `UNIMPLEMENTED`, which says it is behind.

use std::path::PathBuf;

use crate::terminal::Actor;

/// The daemon's build, in `Welcome::daemon_version`: the app has its own daemon of another
/// build restarted for its own; a host's daemon is the host's. Any change to what the daemon
/// runs bumps it (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 31;

/// Who opens a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub kind: ClientKind,
    /// `koyo`, `claude-code`, `codex`: the actor's name before the session's number.
    pub name: String,
    /// The release of Koyo the client came with.
    pub release: String,
    pub pid: u32,
    /// The agent's own session id when the app launched it, for the activity log.
    pub agent_session: Option<String>,
    /// Where the client runs, so `Selector::Current` resolves for a relay's agent.
    pub cwd: Option<PathBuf>,
    /// Whether the client's engine answers a terminal's queries itself.
    pub answers_queries: bool,
    /// The engine whose snapshots the client restores; a daemon of another sends a terminal's
    /// output instead. `None` from a client that shows no terminal.
    pub snapshot_format: Option<String>,
}

impl Hello {
    /// A hello from this process as `kind`, named `name`, of Koyo's `release`: no agent
    /// session, no folder, no engine of its own.
    pub fn new(kind: ClientKind, name: impl Into<String>, release: impl Into<String>) -> Self {
        Hello {
            kind,
            name: name.into(),
            release: release.into(),
            pid: std::process::id(),
            agent_session: None,
            cwd: None,
            answers_queries: false,
            snapshot_format: None,
        }
    }
}

/// Who a client is, which decides who acts through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientKind {
    /// The macOS app: its user is the human.
    App,
    /// The stdio MCP relay an agent runs.
    Relay,
    Mobile,
    /// `koyo-term`, the command-line attach for testing.
    Cli,
    /// A service of Koyo's own, as the workspace service opening a Cloud worktree's processes:
    /// what it does is Koyo's, neither the person's nor an agent's.
    Koyo,
}

/// The session the daemon made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Welcome {
    /// What every other call of the session names it by.
    pub session: String,
    /// Who the daemon takes the session to be.
    pub actor: Actor,
    /// The release of Koyo the daemon came with.
    pub release: String,
    /// Its build, which only the app compares, with its own daemon's (`DAEMON_VERSION`).
    pub daemon_version: u32,
}
