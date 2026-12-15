//! A stream of bytes each way, read as a [`Read`] and written as a [`Write`]: a browser's
//! connection to an Editor (`editor`), and a fetch of commits from one host into another.
//!
//! A fetch of commits from one host into another, as the service of the fetching host joins its
//! two ends: the host that has the commits says which fetch it serves ([`Client::pack`]), the
//! fetching host's own `git fetch`, through the program that is its connection, which fetch it is
//! ([`Client::join`]), and git's bytes then go both ways, each end read as a [`Read`] and written
//! as a [`Write`], HTTP/2 pacing them. Neither call has a deadline once it's answered: git on
//! either side may take its time.

use std::io::{self, Read, Write};
use std::pin::Pin;

use bytes::{Buf as _, Bytes};
use koyo_proto::workspace::v1 as pb;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt as _};
use tonic::Status;

use super::{Client, ClientError, within};
use crate::failure::{Code, Failure};
use crate::moves::FetchId;

/// The most bytes one message carries.
const PIECE: usize = 64 * 1024;
/// How many messages written may wait to be sent before a write waits.
const PIECES_AHEAD: usize = 8;

/// The fetch as the host that has the commits serves it: the `GIT_PROTOCOL` it asks git to
/// speak, what the fetch sends, and where what git answers goes.
pub struct Pack {
    pub protocol: Option<String>,
    pub incoming: Incoming,
    pub outgoing: Outgoing,
}

/// What the other end of a fetch sends, read as it comes; it ends when that end ends its
/// stream.
pub struct Incoming {
    stream: Pin<Box<dyn Stream<Item = Result<Bytes, Status>> + Send>>,
    piece: Bytes,
    release: String,
}

/// Where what this end of a fetch writes goes: dropping it ends this end's stream.
pub struct Outgoing {
    pieces: mpsc::Sender<Bytes>,
}

impl Client {
    /// Opens the connection of the fetch `fetch` to the host this client reaches, which has its
    /// own fetch of it join it: what it asks for, and its bytes both ways.
    pub fn pack(&self, fetch: &FetchId) -> Result<Pack, ClientError> {
        let first = pb::PackRequest {
            kind: Some(pb::pack_request::Kind::Fetch(fetch.0.clone())),
        };
        let (outgoing, written) = outgoing();
        let requests = tokio_stream::once(first).chain(written.map(|data| pb::PackRequest {
            kind: Some(pb::pack_request::Kind::Data(data)),
        }));
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpc = self.rpc.clone();
        let answered = runtime.block_on(within(rpc.pack(requests)))?;
        let mut answers = answered
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        let first = runtime.block_on(within(answers.message()))?;
        let first = first.map_err(|status| ClientError::of(&status, &self.release))?;
        let Some(pb::pack_response::Kind::Fetching(fetching)) = first.and_then(|first| first.kind)
        else {
            return Err(ClientError::Failed(Failure::new(
                Code::Internal,
                format!("the fetch {fetch} ended before it said what it asks for"),
            )));
        };
        let data = answers.filter_map(|answer| match answer {
            Ok(pb::PackResponse {
                kind: Some(pb::pack_response::Kind::Data(data)),
            }) => Some(Ok(data)),
            Ok(_) => None,
            Err(status) => Some(Err(status)),
        });
        Ok(Pack {
            protocol: fetching.protocol,
            incoming: self.incoming(data),
            outgoing,
        })
    }

    /// Joins this host's own fetch `fetch`, asking for the `GIT_PROTOCOL` `protocol`, to the
    /// connection of the host that has its commits, once that comes: its bytes both ways.
    pub fn join(
        &self,
        fetch: &FetchId,
        protocol: Option<String>,
    ) -> Result<(Incoming, Outgoing), ClientError> {
        let first = pb::JoinRequest {
            kind: Some(pb::join_request::Kind::Joining(pb::join_request::Joining {
                fetch: fetch.0.clone(),
                protocol,
            })),
        };
        let (outgoing, written) = outgoing();
        let requests = tokio_stream::once(first).chain(written.map(|data| pb::JoinRequest {
            kind: Some(pb::join_request::Kind::Data(data)),
        }));
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpc = self.rpc.clone();
        let answered = runtime.block_on(within(rpc.join(requests)))?;
        let answers = answered
            .map_err(|status| ClientError::of(&status, &self.release))?
            .into_inner();
        let data = answers.map(|answer| answer.map(|answer| answer.data));
        Ok((self.incoming(data), outgoing))
    }

    pub(super) fn incoming(
        &self,
        data: impl Stream<Item = Result<Bytes, Status>> + Send + 'static,
    ) -> Incoming {
        Incoming {
            stream: Box::pin(data),
            piece: Bytes::new(),
            release: self.release.clone(),
        }
    }
}

/// This end's writing half, and the stream of what it writes.
pub(super) fn outgoing() -> (Outgoing, ReceiverStream<Bytes>) {
    let (pieces, written) = mpsc::channel(PIECES_AHEAD);
    (Outgoing { pieces }, ReceiverStream::new(written))
}

impl Read for Incoming {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.piece.is_empty() {
            let runtime = koyo_rpc::runtime()?;
            match runtime.block_on(self.stream.next()) {
                Some(Ok(piece)) => self.piece = piece,
                Some(Err(status)) => {
                    return Err(io::Error::other(ClientError::of(&status, &self.release)));
                }
                None => return Ok(0),
            }
        }
        let len = self.piece.len().min(buf.len());
        buf[..len].copy_from_slice(&self.piece[..len]);
        self.piece.advance(len);
        Ok(len)
    }
}

impl Write for Outgoing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = buf.len().min(PIECE);
        self.pieces
            .blocking_send(Bytes::copy_from_slice(&buf[..len]))
            .map_err(|_ended| {
                io::Error::new(io::ErrorKind::BrokenPipe, "the stream's connection ended")
            })?;
        Ok(len)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
