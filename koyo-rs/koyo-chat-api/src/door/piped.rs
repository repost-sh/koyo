//! A connection to a door made a pipe: its hello said, then the method that makes it one asked,
//! and once that's answered the stream handed back whole, with what was read of it past the
//! answer, to whatever speaks on the pipe. No reader thread reads it: the lines before the pipe
//! are read here, and nothing past them.

use std::io::{self, BufRead as _, BufReader, Read as _};
use std::time::Duration;

use koyo_frame::{Behind, Side, Stream};
use serde::Deserialize;
use serde_json::value::RawValue;

use super::{
    Client, ErrorCode, Hello, MAX_LINE_BYTES, Met, PROTOCOL, Pipe, WireError, line, pipe_line,
};
use crate::pipes::PipeParams;

/// How long each line may take.
const LINE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub enum DoorError {
    Io(io::Error),
    /// A request that can't be written, or a line that doesn't read.
    Json(serde_json::Error),
    /// The door refused the request.
    Refused(WireError),
    /// The door speaks another protocol: the side behind, and the release it needs.
    Mismatch(Behind),
    /// The connection ended before the answer came.
    Closed,
}

impl std::fmt::Display for DoorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DoorError::Io(error) => write!(f, "{error}"),
            DoorError::Json(error) => write!(f, "{error}"),
            DoorError::Refused(error) => f.write_str(&error.message),
            DoorError::Mismatch(behind) => write!(f, "{behind}"),
            DoorError::Closed => f.write_str("the door closed the connection"),
        }
    }
}

impl std::error::Error for DoorError {}

impl From<io::Error> for DoorError {
    fn from(error: io::Error) -> Self {
        DoorError::Io(error)
    }
}

impl From<serde_json::Error> for DoorError {
    fn from(error: serde_json::Error) -> Self {
        DoorError::Json(error)
    }
}

/// A pipe through the door: the stream, and the bytes of the pipe read with the answer, which
/// come before anything read of the stream from now on.
pub struct Piped<S> {
    pub stream: S,
    pub read: Vec<u8>,
}

/// A door's answer to request `id`: its result, or its refusal.
#[derive(Deserialize)]
struct Reply {
    id: Option<u64>,
    result: Option<Box<RawValue>>,
    error: Option<WireError>,
}

/// Says hello over `stream`, connected to a door, as a process of Koyo's `release`, then asks for
/// the pipe `pipe` of `chat`: answered, the stream as a pipe. A door of another protocol is a
/// `Mismatch`, and a refusal the door's.
pub fn piped<S: Stream>(
    stream: S,
    release: &str,
    pipe: Pipe,
    chat: &PipeParams,
) -> Result<Piped<S>, DoorError> {
    stream.set_read_timeout(Some(LINE_TIMEOUT))?;
    let mut reader = BufReader::new(stream);
    let hello = Hello {
        client: Client { kind: "cli" },
        protocol: PROTOCOL,
        release,
    };
    let said = line(1, "hello", &hello)?;
    let met: Met = match ask(&mut reader, 1, &said) {
        Ok(met) => serde_json::from_str(met.get())?,
        Err(DoorError::Refused(WireError {
            code: ErrorCode::BadRequest,
            ..
        })) => {
            return Err(DoorError::Mismatch(Behind {
                side: Side::Host,
                needs: release.to_owned(),
            }));
        }
        Err(error) => return Err(error),
    };
    let behind = Behind::between((PROTOCOL, release), (met.protocol, &met.release));
    if let Some(behind) = behind {
        return Err(DoorError::Mismatch(behind));
    }
    ask(&mut reader, 2, &pipe_line(pipe, chat)?)?;
    let read = reader.buffer().to_vec();
    let stream = reader.into_inner();
    stream.set_read_timeout(None)?;
    Ok(Piped { stream, read })
}

/// Writes `request`, request `id`, and reads lines until its answer.
fn ask<S: Stream>(
    reader: &mut BufReader<S>,
    id: u64,
    request: &str,
) -> Result<Box<RawValue>, DoorError> {
    reader.get_mut().write_all(request.as_bytes())?;
    let limit = u64::try_from(MAX_LINE_BYTES).map_or(u64::MAX, |limit| limit + 1);
    let mut text = String::new();
    loop {
        text.clear();
        let read = reader.by_ref().take(limit).read_line(&mut text)?;
        if read == 0 {
            return Err(DoorError::Closed);
        }
        if !text.ends_with('\n') {
            return Err(DoorError::Io(io::Error::other(
                "the door sent a line longer than the limit",
            )));
        }
        let reply: Reply = serde_json::from_str(&text)?;
        if reply.id != Some(id) {
            continue;
        }
        return match (reply.result, reply.error) {
            (Some(result), None) => Ok(result),
            (None, Some(error)) => Err(DoorError::Refused(error)),
            _ => Err(DoorError::Io(io::Error::other(
                "the door's answer holds neither a result nor an error",
            ))),
        };
    }
}
