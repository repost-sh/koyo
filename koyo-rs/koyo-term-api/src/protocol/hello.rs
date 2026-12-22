//! A session: who a client is as it opens one (`Hello`, the `Watch` call's request), and the
//! session the daemon made (`Welcome`). What the daemon speaks is the schema's,
//! `proto/koyo/term/v1`; a call it lacks answers `UNIMPLEMENTED`, which says it is behind.

use std::path::PathBuf;

use crate::terminal::Actor;

/// The daemon's build, in `Welcome::daemon_version`: the app has its own daemon of another
/// build restarted for its own; a host's daemon is the host's. Any change to what the daemon
/// runs bumps it (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 45;

/// The oldest daemon this side's calls are taken rightly by: a session with a daemon of a build
/// before it is refused as behind (`ClientError::Behind`), and the person told to update its host.
/// Raised to [`DAEMON_VERSION`] whenever what a client asks of the daemon changes so an older one
/// would take it otherwise.
pub const OLDEST_DAEMON: u32 = 42;

/// Who opens a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub kind: ClientKind,
    /// `koyo`, `claude-code`, `codex`: the actor's name before the session's number.
    pub name: String,
    /// The release of Koyo the client came with.
    pub release: String,
    pub pid: u32,
    /// Where the client runs, so `Selector::Current` resolves for a relay's agent.
    pub cwd: Option<PathBuf>,
    /// The engine whose snapshots the client restores; a daemon of another sends a terminal's
    /// output instead. `None` from a client that shows no terminal.
    pub snapshot_format: Option<String>,
}

impl Hello {
    /// A hello from this process as `kind`, named `name`, of Koyo's `release`: no folder, no
    /// engine of its own.
    pub fn new(kind: ClientKind, name: impl Into<String>, release: impl Into<String>) -> Self {
        Hello {
            kind,
            name: name.into(),
            release: release.into(),
            pid: std::process::id(),
            cwd: None,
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
