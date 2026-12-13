//! The protocol's framing (`docs/chat.md` 4.3): one JSON object a line. The app writes
//! requests; the host writes back a reply to each, and events between them. A reply's result
//! stays raw until the request waiting for it reads it as its method's result.

use std::borrow::Cow;

use serde::de::Error as _;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::events::Event;
use super::methods::Method;

/// The host's version (`docs/chat.md` C9), its build's: the number in the file the host takes
/// its own from, which is a JSON value and a Rust literal both, so an app and the host built
/// beside it can't say two versions. It says which build a host is; whether a client can talk
/// to it is [`PROTOCOL`]'s.
pub const HOST_VERSION: u32 = include!(concat!(
    env!("KOYO_CHECKOUT"),
    "/koyo-js/koyo-agent-host/src/protocol/host-version.json"
));

/// The protocol's number (`docs/remote.md` 5.5): it changes when what's on the wire changes, and
/// a client and a host work together when theirs match. The host's `PROTOCOL`
/// (`koyo-js/koyo-agent-host/src/protocol/wire.ts`) is the same number.
pub const PROTOCOL: u32 = 6;

/// The longest line either side accepts.
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// The most bytes a piece of an attachment holds, written to the host or read back: 4 MiB,
/// which base64 makes 5.6 MiB, under the longest line. The host's
/// (`koyo-js/koyo-agent-host/src/protocol/model.ts`) is the same.
pub const ATTACHMENT_PIECE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    UnknownMethod,
    /// A method before `hello`, or one a client of another protocol may not call.
    NotAllowed,
    ThreadNotFound,
    RunNotFound,
    RequestNotFound,
    Conflict,
    ProviderUnavailable,
    Internal,
    /// What a request names isn't there, as a window pipe the app was asked for and the app's
    /// own refusal of one.
    NotFound,
    /// No app can be reached to serve a window pipe.
    AppNotRunning,
    /// The app and the container's process serve different window tools.
    DaemonVersionMismatch,
    /// A code this build doesn't know, from a newer host.
    #[serde(untagged)]
    Unknown(String),
}

/// Why the host refused a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireError {
    pub code: ErrorCode,
    pub message: String,
    /// Whether asking again may go otherwise; left out when it may not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retryable: bool,
}

/// A line from the host.
#[derive(Debug)]
pub enum Inbound {
    /// The answer to the request `id`; no id when the host couldn't read the request's line.
    Reply {
        id: Option<u64>,
        outcome: Result<Box<RawValue>, WireError>,
    },
    Event(Event),
}

/// A line from the host as it reads, before it's told apart: an event's name and params
/// borrowed from it, as they're read before the line goes; a result kept for its request.
#[derive(Deserialize)]
struct Line<'a> {
    id: Option<u64>,
    result: Option<Box<RawValue>>,
    error: Option<WireError>,
    #[serde(borrow)]
    event: Option<Cow<'a, str>>,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
}

/// Reads one line from the host.
pub fn read(line: &str) -> serde_json::Result<Inbound> {
    let Line {
        id,
        result,
        error,
        event,
        params,
    } = serde_json::from_str(line)?;
    match (event, params, result, error) {
        (Some(event), Some(params), None, None) => Event::read(&event, params).map(Inbound::Event),
        (None, None, Some(result), None) => Ok(Inbound::Reply {
            id: Some(id.ok_or_else(|| serde_json::Error::custom("a result without an id"))?),
            outcome: Ok(result),
        }),
        (None, None, None, Some(error)) => Ok(Inbound::Reply {
            id,
            outcome: Err(error),
        }),
        _ => Err(serde_json::Error::custom(
            "a line holds a result, an error, or an event with its params",
        )),
    }
}

/// The line that asks the host for `M` with `params`, its newline included.
pub fn request_line<M: Method>(id: u64, params: &M::Params) -> serde_json::Result<String> {
    #[derive(Serialize)]
    struct Request<'a, P> {
        id: u64,
        method: &'static str,
        params: &'a P,
    }
    let mut line = serde_json::to_string(&Request {
        id,
        method: M::NAME,
        params,
    })?;
    line.push('\n');
    Ok(line)
}
