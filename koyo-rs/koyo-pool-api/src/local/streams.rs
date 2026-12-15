//! The gateway's calls that carry streams, as [`Client`] makes them: its state followed
//! ([`Snapshots`]), the pool's records written, read and followed ([`Following`]), and the
//! contents a record names read. A stream is waited on one message at a time, on gRPC's runtime,
//! for as long as its reader reads; letting go of it ends the call.

use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::follow_records_response::Kind as Heard;
use koyo_proto::gateway::v1::read_contents_response::Kind as Read;
use koyo_proto::pool::v1 as pb;
use koyo_rpc::call::{Invalid, deadline};
use tonic::Streaming;

use super::client::{CALL_WITHIN, runtime, unread};
use super::{Client, Followed, Snapshot, Writing};
use crate::contents::{PIECE, Sha256};
use crate::convert::refused;
use crate::failure::{ErrorCode, Failure};
use crate::records::{Key, Kind, Record};

/// Each message of a stream the gateway sends, waited for in turn, until it ends, or after the
/// one failure that ended it.
#[derive(Debug)]
struct Messages<M> {
    /// `None` once the stream ended.
    stream: Option<Streaming<M>>,
}

impl<M> Messages<M> {
    fn next_message(&mut self) -> Option<Result<M, Failure>> {
        let stream = self.stream.as_mut()?;
        let heard = match runtime() {
            Ok(runtime) => runtime.block_on(stream.message()),
            Err(failure) => {
                self.stream = None;
                return Some(Err(failure));
            }
        };
        match heard {
            Ok(Some(message)) => Some(Ok(message)),
            Ok(None) => {
                self.stream = None;
                None
            }
            Err(status) => {
                self.stream = None;
                Some(Err(refused(&status)))
            }
        }
    }
}

/// The gateway's state as [`Client::follow`] follows it: each item is the whole of it, the first
/// as it was when the follow began, each after as it was once it changed. It ends when the
/// gateway stops, or after the one failure that ended it.
#[derive(Debug)]
pub struct Snapshots(Messages<gw::FollowGatewayResponse>);

impl Iterator for Snapshots {
    type Item = Result<Snapshot, Failure>;

    fn next(&mut self) -> Option<Result<Snapshot, Failure>> {
        let message = self.0.next_message()?;
        Some(message.and_then(|message| Snapshot::try_from(message).map_err(|why| unread(&why))))
    }
}

/// The changes to the records of the kinds [`Client::follow_records`] follows, in the order the
/// gateway took them, until it stops, or after the one failure that ended them.
#[derive(Debug)]
pub struct Following(Messages<gw::FollowRecordsResponse>);

impl Iterator for Following {
    type Item = Result<Followed, Failure>;

    fn next(&mut self) -> Option<Result<Followed, Failure>> {
        let message = self.0.next_message()?;
        Some(message.and_then(|message| followed(message).map_err(|why| unread(&why))))
    }
}

/// A change `message` says.
fn followed(message: gw::FollowRecordsResponse) -> Result<Followed, Invalid> {
    match message.kind {
        Some(Heard::Taken(taken)) => records(taken.records).map(Followed::Taken),
        Some(Heard::Dropped(dropped)) => (dropped.keys.into_iter())
            .map(Key::try_from)
            .collect::<Result<_, _>>()
            .map(Followed::Dropped),
        Some(Heard::Held(_)) => Err(Invalid(
            "records held came after the last page of them".to_owned(),
        )),
        None => Err(Invalid(
            "a change to the records that says nothing".to_owned(),
        )),
    }
}

fn records(records: Vec<pb::Record>) -> Result<Vec<Record>, Invalid> {
    records.into_iter().map(Record::try_from).collect()
}

impl Client {
    /// Follows the gateway's state: the whole of it now, then the whole again each time it
    /// changes, until the gateway stops or the snapshots are let go.
    pub fn follow(&self) -> Result<Snapshots, Failure> {
        let mut rpc = self.rpc.clone();
        let answered = runtime()?.block_on(async move {
            koyo_rpc::call::within(CALL_WITHIN, rpc.follow_gateway(gw::FollowGatewayRequest {}))
                .await
        });
        let stream = late(answered)?.map_err(|status| refused(&status))?;
        Ok(Snapshots(Messages {
            stream: Some(stream.into_inner()),
        }))
    }

    /// Writes a record of `key`, as `writing` says: the record of it the gateway holds now.
    pub fn write(&self, key: Key, writing: Writing<'_>) -> Result<Record, Failure> {
        use gw::write_records_request::Kind as Sent;
        let (put, pieces) = put(writing);
        let page = gw::Writes {
            writes: vec![gw::Write {
                key: Some(key.into()),
                put: Some(gw::Put { kind: Some(put) }),
            }],
            last: true,
        };
        let sent: Vec<gw::WriteRecordsRequest> = std::iter::once(Sent::Writes(page))
            .chain(pieces.map(|piece| Sent::Piece(piece.to_vec().into())))
            .map(|kind| gw::WriteRecordsRequest { kind: Some(kind) })
            .collect();
        let mut rpc = self.rpc.clone();
        let held = runtime()?.block_on(async move {
            let asked = deadline(tokio_stream::iter(sent), CALL_WITHIN);
            let mut pages = rpc.write_records(asked).await?.into_inner();
            let mut held = Vec::new();
            while let Some(page) = pages.message().await? {
                held.extend(page.records);
            }
            Ok::<_, tonic::Status>(held)
        });
        let held = records(held.map_err(|status| refused(&status))?).map_err(|why| unread(&why))?;
        held.into_iter()
            .next()
            .ok_or_else(|| Failure::new(ErrorCode::Internal, "the gateway said no record back"))
    }

    /// The records of `kind` the gateway holds now.
    pub fn records(&self, kind: &Kind) -> Result<Vec<Record>, Failure> {
        let asked = deadline(
            gw::ListRecordsRequest {
                kind: kind.to_string(),
            },
            CALL_WITHIN,
        );
        let mut rpc = self.rpc.clone();
        let held = runtime()?.block_on(async move {
            let mut pages = rpc.list_records(asked).await?.into_inner();
            let mut held = Vec::new();
            while let Some(page) = pages.message().await? {
                held.extend(page.records);
            }
            Ok::<_, tonic::Status>(held)
        });
        records(held.map_err(|status| refused(&status))?).map_err(|why| unread(&why))
    }

    /// Follows the records of `kinds`: those the gateway holds now, and each change to them as
    /// the gateway takes it, until it stops or the changes are let go.
    pub fn follow_records(&self, kinds: &[Kind]) -> Result<(Vec<Record>, Following), Failure> {
        let asked = gw::FollowRecordsRequest {
            kinds: kinds.iter().map(ToString::to_string).collect(),
        };
        let mut rpc = self.rpc.clone();
        let runtime = runtime()?;
        let held = runtime.block_on(async move {
            koyo_rpc::call::within(CALL_WITHIN, async move {
                let mut stream = rpc.follow_records(asked).await?.into_inner();
                let mut held = Vec::new();
                loop {
                    match stream.message().await?.and_then(|message| message.kind) {
                        Some(Heard::Held(page)) => {
                            held.extend(page.records);
                            if page.last {
                                return Ok((held, stream));
                            }
                        }
                        _ => {
                            return Err(tonic::Status::internal(
                                "the follow didn't begin with the records held",
                            ));
                        }
                    }
                }
            })
            .await
        });
        let (held, stream) = late(held)?.map_err(|status| refused(&status))?;
        let held = records(held).map_err(|why| unread(&why))?;
        Ok((
            held,
            Following(Messages {
                stream: Some(stream),
            }),
        ))
    }

    /// The contents named `sha256`; [`ErrorCode::NoContents`] when the gateway keeps none by that
    /// hash.
    pub fn contents(&self, sha256: Sha256) -> Result<Vec<u8>, Failure> {
        let asked = deadline(
            gw::ReadContentsRequest {
                sha256: sha256.as_bytes().to_vec().into(),
            },
            CALL_WITHIN,
        );
        let mut rpc = self.rpc.clone();
        let read = runtime()?.block_on(async move {
            let mut read = rpc.read_contents(asked).await?.into_inner();
            let mut size = None;
            let mut contents = Vec::new();
            while let Some(message) = read.message().await? {
                match (message.kind, size) {
                    (Some(Read::Size(said)), None) => size = Some(said),
                    (Some(Read::Piece(piece)), Some(said))
                        if (contents.len() + piece.len()) as u64 <= said =>
                    {
                        contents.extend_from_slice(&piece);
                    }
                    _ => return Err(tonic::Status::internal("contents that aren't as said")),
                }
            }
            Ok::<_, tonic::Status>((size, contents))
        });
        match read.map_err(|status| refused(&status))? {
            (Some(size), contents) if contents.len() as u64 == size => Ok(contents),
            _ => Err(Failure::new(
                ErrorCode::Internal,
                "the contents came short of their size",
            )),
        }
    }
}

/// What a write puts, and the pieces of the contents it puts, if it does.
fn put(writing: Writing<'_>) -> (gw::put::Kind, std::slice::Chunks<'_, u8>) {
    use gw::put::Kind as Put;
    match writing {
        Writing::Bytes(bytes) => (
            Put::Bytes(bytes.as_slice().to_vec().into()),
            [].chunks(PIECE),
        ),
        Writing::Removed => (Put::Removed(pb::Removed {}), [].chunks(PIECE)),
        Writing::Contents {
            contents,
            executable,
        } => (
            Put::Contents(gw::PutContents {
                size: contents.len() as u64,
                executable,
            }),
            contents.chunks(PIECE),
        ),
    }
}

/// A stream's answer, or this side's failure when it didn't come within [`CALL_WITHIN`].
fn late<T, E>(answered: Result<T, E>) -> Result<T, Failure> {
    answered.map_err(|_late| {
        Failure::new(
            ErrorCode::Internal,
            format!("the gateway didn't answer within {CALL_WITHIN:?}"),
        )
    })
}
