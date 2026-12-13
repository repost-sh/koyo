//! The handshake: the client's `Hello`, and the daemon's `Welcome` or its refusal. Two sides
//! work together when they speak the same protocol (`docs/remote.md` 5.5); one that is
//! behind is told which release it needs. The hello keeps the form protocol 4 gave it, its
//! `protocol` and its client's `version`, the release, among the rest, so a daemon of any
//! protocol reads it and refuses one it doesn't speak; from protocol 5 on the refusal says
//! what the daemon speaks, so a side behind can always be told.

use std::path::PathBuf;
use std::time::Duration;

use koyo_frame::{Behind, Side};
use serde::{Deserialize, Serialize};

use super::{ErrorCode, ErrorDetails, ProtocolError};
use crate::terminal::Actor;

/// The protocol this crate speaks; a daemon speaks exactly one. It changes when what's on
/// the wire changes, a snapshot's encoding included, which is the engine's own: 2 added
/// `Pin`; 3 pins at `cells` rather than a `size`; 4 added `Theme`; 5 welcomes with the
/// daemon's release in place of its engine and snapshot format, says it in a refusal, and
/// sends a paste as a frame; 6 reads logs, screenshots and diagnostics as requests, and opens
/// by `Naming` and `Program`, which the host builds.
pub const PROTOCOL: u32 = 6;
/// The daemon's build, in `Welcome::daemon_version`: the app has its own daemon of another
/// build restarted for its own (`docs/terminals.md` 5.1); a host's daemon is the host's.
/// Any change to what the daemon runs bumps it (`script/daemon-version`).
pub const DAEMON_VERSION: u32 = 27;

/// How long either side of the handshake waits for the other's half: the client for the
/// welcome, the daemon for the hello.
pub const HANDSHAKE_LIMIT: Duration = Duration::from_secs(30);

/// What a side speaks: its protocol, and the release of Koyo it came with, as a refusal says
/// it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Speaks {
    pub protocol: u32,
    pub release: String,
}

/// The part of a hello every protocol keeps, which a daemon reads before the rest: a hello
/// it couldn't read whole is still refused, saying what the daemon speaks.
#[derive(Deserialize)]
pub struct HelloHead {
    protocol: u32,
    client: ClientRelease,
}

#[derive(Deserialize)]
struct ClientRelease {
    version: String,
}

impl HelloHead {
    /// What the hello says its client speaks.
    pub fn speaks(self) -> Speaks {
        Speaks {
            protocol: self.protocol,
            release: self.client.version,
        }
    }
}

impl ProtocolError {
    /// The daemon's refusal of a hello in another protocol, saying what it speaks.
    pub fn speaks_other(ours: Speaks, theirs: u32) -> ProtocolError {
        let message = format!(
            "this daemon speaks protocol {}, the client protocol {theirs}",
            ours.protocol
        );
        ProtocolError::new(ErrorCode::DaemonVersionMismatch, message)
            .with_details(ErrorDetails::Speaks(ours))
    }

    /// Which side is behind, when this is the refusal of a hello in `ours` by a side that
    /// speaks another protocol. A daemon has said what it speaks since protocol 5, so one
    /// that refuses without saying is of an earlier protocol, behind this side.
    pub fn behind(&self, ours: &Speaks) -> Option<Behind> {
        if self.code != ErrorCode::DaemonVersionMismatch {
            return None;
        }
        match self.details.as_deref() {
            Some(ErrorDetails::Speaks(theirs)) => Behind::between(
                (ours.protocol, &ours.release),
                (theirs.protocol, &theirs.release),
            ),
            None => Some(Behind {
                side: Side::Host,
                needs: ours.release.clone(),
            }),
            Some(_) => None,
        }
    }
}

/// The client's first frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub client: ClientInfo,
    pub auth: Auth,
    /// Named optional features the client understands, matched against `Welcome::features`.
    pub capabilities: Vec<String>,
    /// Where the client runs, so `Selector::Current` resolves for a relay's agent.
    pub cwd: Option<PathBuf>,
}

impl Hello {
    /// A hello from this process as `kind`, named `name`, of Koyo's `release`: no session, no
    /// authentication, no capabilities, no folder.
    pub fn new(kind: ClientKind, name: impl Into<String>, release: impl Into<String>) -> Self {
        Hello {
            protocol: PROTOCOL,
            client: ClientInfo {
                kind,
                name: name.into(),
                version: release.into(),
                pid: std::process::id(),
                session: None,
            },
            auth: Auth::None,
            capabilities: Vec::new(),
            cwd: None,
        }
    }

    /// What the hello says its client speaks.
    pub fn speaks(&self) -> Speaks {
        Speaks {
            protocol: self.protocol,
            release: self.client.version.clone(),
        }
    }
}

/// Who connected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub kind: ClientKind,
    /// `koyo`, `claude-code`, `codex`: the actor's name before the connection id.
    pub name: String,
    /// The release of Koyo the client came with.
    pub version: String,
    pub pid: u32,
    /// The agent's own session id when the app launched it, for the activity log.
    pub session: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Auth {
    /// The socket's permissions and peer credentials are the check.
    None,
    Token(serde_bytes::ByteBuf),
}

/// The daemon's answer to a `Hello` in its protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u32,
    /// The release of Koyo the daemon came with.
    pub release: String,
    /// Its build, which only the app compares, with its own daemon's (`DAEMON_VERSION`).
    pub daemon_version: String,
    pub client_id: u32,
    /// Who the daemon takes this connection to be.
    pub actor: Actor,
    pub features: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speaks(protocol: u32, release: &str) -> Speaks {
        Speaks {
            protocol,
            release: release.into(),
        }
    }

    #[test]
    fn a_refusal_that_doesnt_say_what_it_speaks_is_from_a_daemon_behind() {
        let ours = speaks(5, "1.8.0");
        let earlier = ProtocolError::new(ErrorCode::DaemonVersionMismatch, "protocol 4");
        assert_eq!(
            earlier.behind(&ours),
            Some(Behind {
                side: Side::Host,
                needs: "1.8.0".into()
            })
        );
        let same = ProtocolError::speaks_other(speaks(5, "1.8.1"), 5);
        assert_eq!(same.behind(&ours), None);
        let other = ProtocolError::new(ErrorCode::ScopeDenied, "no token");
        assert_eq!(other.behind(&ours), None);
    }
}
