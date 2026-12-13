//! Who a client of the host is, and the protocol it speaks (`hello`), as
//! `koyo-js/koyo-agent-host/src/protocol/methods.ts` has them.

use serde::{Deserialize, Serialize};

use super::wire::PROTOCOL;

/// What a client of the host is, in the words the terminal daemon's clients say theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    /// Koyo's app on a Mac.
    App,
    /// Koyo on a phone.
    Mobile,
    /// A service of Koyo's own, as the workspace service moving a worktree's chats: neither the
    /// person's window nor an agent.
    Koyo,
    /// Koyo's command line, as `koyo cli-chat run` starting a chat's CLI.
    Cli,
    Test,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub kind: ClientKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub client: ClientInfo,
    /// The protocol the client speaks.
    pub protocol: u32,
    /// The release of Koyo the client came with, as `0.2.0`.
    pub release: String,
}

impl HelloParams {
    /// The hello of a client of `kind` from release `release`, in this build's protocol. The
    /// release is the program's own, which it hands over: the crate doesn't know it.
    pub fn new(kind: ClientKind, release: impl Into<String>) -> HelloParams {
        HelloParams {
            client: ClientInfo { kind },
            protocol: PROTOCOL,
            release: release.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloResult {
    /// The protocol the host speaks.
    pub protocol: u32,
    /// The release of Koyo the host came with.
    pub release: String,
    /// The host's build (`HOST_VERSION`).
    pub version: u32,
    pub pid: u32,
    /// A run is live, a request waits or another client is here, so another build waits to
    /// replace it.
    pub busy: bool,
}
