//! The caller's half of the wire's hello (`wire`): what a gateway does to reach another, and a
//! phone to reach a host.

use std::fmt;
use std::io;
use std::net::TcpStream;
use std::time::Duration;

use crate::device::{Challenge, DeviceId, Signer};
use crate::framing::{self, Deadline, FrameError};
use crate::pool::{Entry, Pool};
use crate::secret::Secret;
use crate::text::Release;
use crate::wire::{
    Behind, Greeting, Hello, HelloBack, Intent, Label, Proof, Refusal, Side, Transcript, Verdict,
    WIRE,
};

/// How long a hello may take, the whole of it, on either side.
pub const HELLO_WAIT: Duration = Duration::from_secs(10);

/// How many callers a host lets be in their hello at once. A hello takes a moment, and the
/// members of a pool are few, so more than this at once are callers that prove nothing: one more
/// is dropped as it is taken, until one of these ends.
pub const HELLO_CALLERS: usize = 64;

/// A call to make.
pub struct Dial<'a> {
    pub signer: &'a dyn Signer,
    /// The release this side came with.
    pub release: &'a Release,
    pub intent: Intent,
    /// The caller on itself, signed by `signer`.
    pub entry: Entry,
    /// The member the caller means to reach; `None` to join with a code, when any key will do.
    pub expect: Option<DeviceId>,
    pub code: Option<Secret>,
}

/// A call the host took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialed {
    /// The key the host proved.
    pub host: DeviceId,
    pub admission: Admission,
}

/// What the host admitted the caller with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Admission {
    /// The caller was a member: the host's own entry.
    Member(Entry),
    /// The code made the caller a member: the host's pool, the caller in it.
    Joined(Pool),
}

#[derive(Debug)]
pub enum DialError {
    Frame(FrameError),
    /// The host speaks another wire number: which side is behind, and the release it needs.
    Mismatch(Behind),
    /// The host at the address proved another key than the member meant.
    WrongKey {
        expected: DeviceId,
        found: DeviceId,
    },
    /// The host's signature didn't prove the key it named.
    BadProof,
    Refused(Refusal),
}

impl fmt::Display for DialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DialError::Frame(error) => write!(f, "{error}"),
            DialError::Mismatch(behind) => write!(f, "{behind}"),
            DialError::WrongKey { expected, found } => {
                write!(f, "the host there is {found}, not {expected}")
            }
            DialError::BadProof => f.write_str("the host didn't prove its key"),
            DialError::Refused(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl std::error::Error for DialError {}

impl From<FrameError> for DialError {
    fn from(error: FrameError) -> Self {
        DialError::Frame(error)
    }
}

impl From<io::Error> for DialError {
    fn from(error: io::Error) -> Self {
        DialError::Frame(FrameError::from(error))
    }
}

/// Says hello over `stream`, connected to a host's gateway, and proves `dial.signer`'s key, all
/// within [`HELLO_WAIT`]. On success the stream is the connection `dial.intent` asked for, with
/// no timeouts left set.
pub fn dial(stream: &TcpStream, dial: Dial<'_>) -> Result<Dialed, DialError> {
    let mut hello = Deadline::after(stream, HELLO_WAIT);
    let challenge = Challenge::new()?;
    framing::write(
        &mut hello,
        &Hello {
            wire: WIRE,
            release: dial.release.clone(),
            key: dial.signer.device(),
            challenge,
            intent: dial.intent,
            entry: dial.entry,
        },
    )?;
    let payload = framing::read_payload(&mut hello)?;
    let greeting: Greeting = framing::decode(&payload)?;
    if let Some(behind) = Behind::between(&Greeting::this(dial.release), &greeting) {
        return Err(DialError::Mismatch(behind));
    }
    let back: HelloBack = framing::decode(&payload)?;
    if let Some(expected) = dial.expect.filter(|expected| *expected != back.key) {
        return Err(DialError::WrongKey {
            expected,
            found: back.key,
        });
    }
    let transcript = Transcript {
        caller: dial.signer.device(),
        caller_address: stream.local_addr()?,
        host: back.key,
        host_address: stream.peer_addr()?,
    };
    if !back.key.verifies(
        &transcript.message(Label::Hello, Side::Host, &challenge),
        &back.proof,
    ) {
        return Err(DialError::BadProof);
    }
    framing::write(
        &mut hello,
        &Proof {
            proof: dial.signer.sign(&transcript.message(
                Label::Hello,
                Side::Caller,
                &back.challenge,
            )),
            code: dial.code,
        },
    )?;
    let verdict: Verdict = framing::read(&mut hello)?;
    stream.set_read_timeout(None)?;
    stream.set_write_timeout(None)?;
    match verdict {
        Verdict::Admitted(entry) => Ok(Dialed {
            host: back.key,
            admission: Admission::Member(entry),
        }),
        Verdict::Joined(pool) => Ok(Dialed {
            host: back.key,
            admission: Admission::Joined(pool),
        }),
        Verdict::Refused(refusal) => Err(DialError::Refused(refusal)),
    }
}
