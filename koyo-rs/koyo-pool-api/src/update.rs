//! The request to update (`docs/remote.md` 5.5, 7.6): what a member of the pool sends a host to
//! have it update to the member's release, which the host takes whatever wire number either
//! speaks. A host behind has no control connection to anyone (`wire`), so the request is a
//! connection of its own, whose frames keep their form across numbers: fields are only ever
//! added, as to the hello's two first fields and [`Greeting`](crate::wire::Greeting).
//!
//! 1. The caller's first frame, [`Opening`], starts as every hello does, its wire number and
//!    release, and names the update with the caller's key and a challenge. A host reads it before
//!    it checks the number.
//! 2. The host proves its key, [`Proven`]: it signs the caller's challenge over a fixed label
//!    that holds no wire number ([`Label::Update`]), and gives a challenge of its own.
//! 3. The caller proves its key the same way and says what to update to, [`Ask`]: the version and,
//!    for each Linux processor, where its artifact is, its SHA-256 and what it weighs; and whether
//!    to go ahead though it ends the terminals and the chats at work there.
//! 4. The host says what came of it in [`Said`] frames: refused, as a caller not in the pool is;
//!    or each step as the update takes it, then how it ended. An update that restarts the host's
//!    gateway ends the connection with that restart, its last act.

use std::fmt;
use std::io;
use std::net::TcpStream;

use serde::{Deserialize, Serialize};

use crate::device::{Challenge, DeviceId, Signature, Signer};
use crate::dial::HELLO_WAIT;
use crate::framing::{self, Deadline, FrameError};
use crate::text::Release;
use crate::wire::{Label, Side, Transcript, WIRE};

/// The caller's first frame: a hello's two first fields, then the update's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opening {
    pub wire: u32,
    pub release: Release,
    pub update: Asking,
}

/// Who asks to update: the key the caller says it holds, proven by its [`Ask`], and the
/// challenge for the host to sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asking {
    pub key: DeviceId,
    pub challenge: Challenge,
}

/// What a host reads every first frame as, before it checks the wire number: whether it asks to
/// update. A hello has no `update`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct First {
    #[serde(default)]
    pub update: Option<Asking>,
}

/// The host's answer to an [`Opening`]: its number and release, its key, proven by its signature
/// of the caller's challenge, and a challenge for the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proven {
    pub wire: u32,
    pub release: Release,
    pub key: DeviceId,
    pub challenge: Challenge,
    pub proof: Signature,
}

/// The caller's proof of its key, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    pub proof: Signature,
    pub version: Release,
    pub artifacts: Vec<Artifact>,
    pub end_terminals: bool,
}

impl Ask {
    /// What it asks, without the proof.
    pub fn request(self) -> Request {
        Request {
            version: self.version,
            artifacts: self.artifacts,
            end_terminals: self.end_terminals,
        }
    }
}

/// An update asked for: to `version`; a Linux host fetching its processor's artifact of it, a
/// Mac reading its own release's feed; ending the terminals and the chats at work there only when
/// `end_terminals`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub version: Release,
    pub artifacts: Vec<Artifact>,
    pub end_terminals: bool,
}

/// The Linux artifact of the release for one processor, as the asking device's own release
/// says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// Its target, `aarch64-unknown-linux-gnu` or `x86_64-unknown-linux-gnu`.
    pub target: String,
    /// The `https://` address of the folder it is in.
    pub address: String,
    /// In lowercase hex.
    pub sha256: String,
    pub bytes: u64,
}

impl Request {
    /// The artifact for `target`, if the request carries one.
    pub fn artifact(&self, target: &str) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.target == target)
    }
}

/// What the host says, frame after frame, once it has the [`Ask`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// Nothing more on this connection.
    Refused(Refused),
    /// The update took a step.
    Step(Step),
    /// How it ended, the last frame.
    Ended(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refused {
    NotInPool,
    /// Removed for good.
    Removed,
    /// The caller's signature didn't prove the key it named.
    BadProof,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refused::NotInPool => "this device isn't in that host's pool",
            Refused::Removed => "this device was removed from the pool",
            Refused::BadProof => "the key wasn't proven",
        })
    }
}

/// A step of an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The release downloads: so much of what it weighs has come.
    Downloading { received: u64, of: u64 },
    /// It came whole, and is checked.
    Checking,
    /// It's taken out of what came.
    Unpacking,
    /// It's put in place of the version that runs.
    Installing,
    /// It's the version installed.
    Installed,
    /// A daemon restarts into it. The gateway is the last, and its restart ends the connection.
    Restarting(Daemon),
}

/// A daemon an update restarts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Daemon {
    Terminals,
    Chats,
    Workspace,
    Gateway,
}

/// How an update ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The version asked for is the one installed, and its daemons run it.
    Updated,
    /// It ran already: nothing was done.
    Current,
    /// It would end these, and wasn't told it may: nothing was done.
    Held {
        terminals: Vec<Terminal>,
        chats: Vec<String>,
    },
    /// Why it couldn't, a sentence. What ran runs as it did.
    Failed(String),
}

/// A terminal whose process runs on the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
    pub name: String,
    /// Where its shell is, as it last said.
    pub folder: String,
}

/// A request to send.
pub struct Call<'a> {
    pub signer: &'a dyn Signer,
    /// The release this side came with.
    pub release: &'a Release,
    /// The member the caller means to reach.
    pub expect: DeviceId,
    pub request: Request,
}

#[derive(Debug)]
pub enum CallError {
    Frame(FrameError),
    /// The host at the address proved another key than the member meant.
    WrongKey {
        expected: DeviceId,
        found: DeviceId,
    },
    /// The host's signature didn't prove the key it named.
    BadProof,
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::Frame(error) => write!(f, "{error}"),
            CallError::WrongKey { expected, found } => {
                write!(f, "the host there is {found}, not {expected}")
            }
            CallError::BadProof => f.write_str("the host didn't prove its key"),
        }
    }
}

impl std::error::Error for CallError {}

impl From<FrameError> for CallError {
    fn from(error: FrameError) -> Self {
        CallError::Frame(error)
    }
}

impl From<io::Error> for CallError {
    fn from(error: io::Error) -> Self {
        CallError::Frame(FrameError::from(error))
    }
}

/// Asks the host whose gateway `stream` is connected to to update, both keys proven, all within
/// [`HELLO_WAIT`]: what the host proved, its number and release among it. Then the stream
/// carries what the host says, [`Said`] frames, with no timeouts left set.
pub fn call(stream: &TcpStream, call: Call<'_>) -> Result<Proven, CallError> {
    let mut asking = Deadline::after(stream, HELLO_WAIT);
    let challenge = Challenge::new()?;
    framing::write(
        &mut asking,
        &Opening {
            wire: WIRE,
            release: call.release.clone(),
            update: Asking {
                key: call.signer.device(),
                challenge,
            },
        },
    )?;
    let proven: Proven = framing::read(&mut asking)?;
    if proven.key != call.expect {
        return Err(CallError::WrongKey {
            expected: call.expect,
            found: proven.key,
        });
    }
    let transcript = Transcript {
        caller: call.signer.device(),
        caller_address: stream.local_addr()?,
        host: proven.key,
        host_address: stream.peer_addr()?,
    };
    if !proven.key.verifies(
        &transcript.message(Label::Update, Side::Host, &challenge),
        &proven.proof,
    ) {
        return Err(CallError::BadProof);
    }
    let Request {
        version,
        artifacts,
        end_terminals,
    } = call.request;
    framing::write(
        &mut asking,
        &Ask {
            proof: call.signer.sign(&transcript.message(
                Label::Update,
                Side::Caller,
                &proven.challenge,
            )),
            version,
            artifacts,
            end_terminals,
        },
    )?;
    stream.set_read_timeout(None)?;
    stream.set_write_timeout(None)?;
    Ok(proven)
}

#[cfg(test)]
mod tests;
