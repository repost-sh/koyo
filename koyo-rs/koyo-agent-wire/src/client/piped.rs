//! A connection to the host made a pipe: its hello said, then the method that makes it one
//! asked (`pipe.serve`, `pipe.window`, `pipe.terminals`), and once that's answered the stream
//! handed back whole, with what was read of it past the answer, to whatever speaks on the pipe.
//! No reader thread reads it: the lines before the pipe are read here, and nothing past them.

use std::io::{self, BufRead as _, BufReader, Read as _};

use koyo_frame::{Behind, Stream};

use super::{ClientError, REQUEST_TIMEOUT, met};
use crate::protocol::methods::{Empty, Hello, HelloParams, Method};
use crate::protocol::wire::{self, Inbound, MAX_LINE_BYTES};

/// A pipe through the host: the stream, and the bytes of the pipe read with the answer, which
/// come before anything read of the stream from now on.
pub struct Piped<S> {
    pub stream: S,
    pub read: Vec<u8>,
}

/// Says `hello` over `stream`, connected to the host, then asks for `M` with `params`, which
/// makes the connection a pipe: answered, the stream as a pipe. A host of another protocol, or
/// one that can't read the hello, is a `Mismatch`, and a refusal the host's. Each line waits as
/// long as a request does.
pub fn piped<M, S>(stream: S, hello: &HelloParams, params: &M::Params) -> Result<Piped<S>, ClientError>
where
    M: Method<Result = Empty>,
    S: Stream,
{
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    let mut reader = BufReader::new(stream);
    let met = met(hello, ask::<Hello, S>(&mut reader, 1, hello))?;
    let behind = Behind::between((hello.protocol, &hello.release), (met.protocol, &met.release));
    if let Some(behind) = behind {
        return Err(ClientError::Mismatch(behind));
    }
    ask::<M, S>(&mut reader, 2, params)?;
    let read = reader.buffer().to_vec();
    let stream = reader.into_inner();
    stream.set_read_timeout(None)?;
    Ok(Piped { stream, read })
}

/// Asks for `M` as request `id` and reads lines until its answer, past any event.
fn ask<M: Method, S: Stream>(
    reader: &mut BufReader<S>,
    id: u64,
    params: &M::Params,
) -> Result<M::Result, ClientError> {
    reader.get_mut().write_all(wire::request_line::<M>(id, params)?.as_bytes())?;
    let limit = u64::try_from(MAX_LINE_BYTES).map_or(u64::MAX, |limit| limit + 1);
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.by_ref().take(limit).read_line(&mut line)?;
        if read == 0 {
            return Err(ClientError::Closed);
        }
        if !line.ends_with('\n') {
            return Err(ClientError::Io(io::Error::other(
                "the agent host sent a line longer than the limit",
            )));
        }
        match wire::read(&line)? {
            Inbound::Reply {
                id: Some(answered),
                outcome,
            } if answered == id => {
                return match outcome {
                    Ok(result) => Ok(serde_json::from_str(result.get())?),
                    Err(error) => Err(ClientError::Host(error)),
                };
            }
            Inbound::Reply { .. } | Inbound::Event(_) => {}
        }
    }
}
