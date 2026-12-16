//! Showing a terminal in a view: a stream of the session's for that view alone, which says
//! first what to show, then carries what the client types and the view's size one way and the
//! terminal's output the other. A session has as many as it has views.

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender};
use koyo_proto::term::v1 as pb;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use super::{ClientError, Connection, within};
use koyo_rpc::call::required;

use crate::convert::from_failure;
use crate::protocol::{AttachMode, ProtocolError};
use crate::terminal::{Handle, Size, TerminalRecord};

/// What a client types may run this many messages ahead of the daemon taking them, past which
/// it's refused rather than kept.
const TYPED_AHEAD: usize = 256;

/// Output from `offset` on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub offset: u64,
    pub bytes: Bytes,
}

/// A piece of the screen as of `offset`: piece `chunk` of `of`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotChunk {
    pub offset: u64,
    pub chunk: u32,
    pub of: u32,
    pub bytes: Bytes,
}

/// What reaches a client showing a terminal, after `Attached`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Output(Output),
    Snapshot(SnapshotChunk),
    /// The client fell behind and output was dropped; a snapshot follows once it catches up.
    Lagging,
    /// What it typed, or a size it asked for, was refused.
    Refused(ProtocolError),
}

/// A terminal shown: the terminal as it was attached, where its stream starts, the frames from
/// there on, which end with the stream, what the client types it through, and the stream
/// itself, which lasts as long as `reading` does.
pub struct Attachment {
    pub record: TerminalRecord,
    pub offset: u64,
    pub frames: Receiver<Frame>,
    pub typist: Typist,
    pub reading: Reading,
}

/// What a client types into a terminal it shows, and how it sizes its view. Its clones type
/// into the same stream.
#[derive(Clone, Debug)]
pub struct Typist {
    tx: mpsc::Sender<pb::AttachRequest>,
}

impl Typist {
    /// Bytes typed.
    pub fn input(&self, bytes: &[u8]) -> Result<(), ClientError> {
        self.send(pb::attach_request::Kind::Input(Bytes::copy_from_slice(bytes)))
    }

    /// Text pasted, which the daemon brackets as the program asked.
    pub fn paste(&self, text: &str) -> Result<(), ClientError> {
        self.send(pb::attach_request::Kind::Paste(text.to_owned()))
    }

    /// The view's new size, which sizes the terminal while the view leads. A size the daemon
    /// refuses comes back as [`Frame::Refused`]; the terminal's size as it is then, as an
    /// event.
    pub fn resize(&self, size: Size) -> Result<(), ClientError> {
        self.send(pb::attach_request::Kind::Resize(size.into()))
    }

    /// Makes this view lead the terminal's size and theme without writing to its program.
    pub fn lead(&self) -> Result<(), ClientError> {
        self.send(pb::attach_request::Kind::Lead(pb::Lead {}))
    }

    fn send(&self, kind: pb::attach_request::Kind) -> Result<(), ClientError> {
        let request = pb::AttachRequest { kind: Some(kind) };
        self.tx.try_send(request).map_err(|refused| match refused {
            mpsc::error::TrySendError::Full(_) => ClientError::Timeout,
            mpsc::error::TrySendError::Closed(_) => ClientError::Closed,
        })
    }
}

/// The stream a terminal is shown on: dropping it lets the terminal go, which keeps running.
pub struct Reading {
    task: tokio::task::AbortHandle,
}

impl Reading {
    /// Whether the stream ended, let go here or by the daemon.
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Connection {
    /// Shows `handle` in a view of `size`: its stream starts with a snapshot, or with the
    /// output from `since` on when the view showed it up to there and the daemon still holds
    /// it. Every attach is a view of its own, however many of the session's show the terminal.
    pub fn attach(
        &self,
        handle: &Handle,
        size: Option<Size>,
        mode: AttachMode,
        since: Option<u64>,
    ) -> Result<Attachment, ClientError> {
        let start = pb::AttachRequest {
            kind: Some(pb::attach_request::Kind::Start(pb::AttachStart {
                handle: handle.0.clone(),
                size: size.map(Into::into),
                mode: pb::AttachMode::from(mode).into(),
                since_offset: since,
            })),
        };
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let mut rpc = self.rpc.clone();
        let release = self.release.clone();
        runtime.block_on(async move {
            let failed = |status: &tonic::Status| ClientError::of(status, &release);
            let (tx, rx) = mpsc::channel(TYPED_AHEAD);
            tx.send(start).await.map_err(|_closed| ClientError::Closed)?;
            let mut stream = within(rpc.attach(ReceiverStream::new(rx)))
                .await?
                .map_err(|status| failed(&status))?
                .into_inner();
            let first = within(stream.message())
                .await?
                .map_err(|status| failed(&status))?;
            let Some(pb::AttachResponse {
                kind: Some(pb::attach_response::Kind::Attached(attached)),
            }) = first
            else {
                return Err(ClientError::Closed);
            };
            let record = required(attached.terminal, "terminal")?.try_into()?;
            let (frames_tx, frames) = crossbeam_channel::unbounded();
            let task = tokio::spawn(read(stream, frames_tx)).abort_handle();
            Ok(Attachment {
                record,
                offset: attached.offset,
                frames,
                typist: Typist { tx },
                reading: Reading { task },
            })
        })
    }
}

/// Hands what the stream brings on until it ends.
async fn read(mut stream: tonic::Streaming<pb::AttachResponse>, frames: Sender<Frame>) {
    use pb::attach_response::Kind;
    loop {
        let message = match stream.message().await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(status) => {
                log::debug!("a terminal's stream ended: {status}");
                break;
            }
        };
        let frame = match message.kind {
            Some(Kind::Output(output)) => Frame::Output(Output {
                offset: output.offset,
                bytes: output.data,
            }),
            Some(Kind::Snapshot(snapshot)) => Frame::Snapshot(SnapshotChunk {
                offset: snapshot.offset,
                chunk: snapshot.chunk,
                of: snapshot.of,
                bytes: snapshot.data,
            }),
            Some(Kind::Lagging(_)) => Frame::Lagging,
            Some(Kind::Refused(refusal)) => Frame::Refused(from_failure(
                refusal.message,
                refusal.failure.unwrap_or_default(),
            )),
            Some(Kind::Attached(_)) | None => continue,
        };
        if frames.send(frame).is_err() {
            break;
        }
    }
}
