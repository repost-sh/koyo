//! The records this user's processes write (`GatewayService.WriteRecords`), read off the call's
//! stream where it may block: pages of writes, each followed by the contents its writes put, in
//! pieces, which go into files of their own as they come; then all of them written together
//! (`Gateway::write_records`). A write whose pages or contents don't come whole writes nothing.

use std::sync::Arc;

use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{Key, Record, Value};
use koyo_pool_api::convert::refusal;
use koyo_proto::gateway::v1 as gw;
use koyo_proto::pool::v1 as pb;
use tokio::runtime::Handle;
use tonic::{Status, Streaming};

use crate::contents;
use crate::gateway::{Gateway, Over, Writing};

/// Writes the records the pages on `writes` say, their contents taken from it too, together: the
/// record of each key held now, in the order written. It blocks, reading the call's stream on the
/// runtime it's on.
pub fn write(
    gateway: &Arc<Gateway>,
    writes: &mut Streaming<gw::WriteRecordsRequest>,
) -> Result<Vec<Record>, Status> {
    let runtime = Handle::current();
    let mut next = || {
        (runtime.block_on(writes.message())).map(|message| message.and_then(|message| message.kind))
    };
    let mut writings = Vec::new();
    loop {
        let page = match next()? {
            Some(gw::write_records_request::Kind::Writes(page)) => page,
            Some(gw::write_records_request::Kind::Piece(_)) => {
                return Err(Status::invalid_argument(
                    "a piece came where a page was due",
                ));
            }
            None => {
                return Err(Status::invalid_argument(
                    "the writes ended before their last page",
                ));
            }
        };
        for write in page.writes {
            let key = Key::try_from(koyo_rpc::call::required(write.key, "the write's key")?)?;
            let put = koyo_rpc::call::required(write.put.and_then(|put| put.kind), "the write")?;
            let (value, whole) = match put {
                gw::put::Kind::Bytes(bytes) => {
                    let value = Value::try_from(pb::Value {
                        kind: Some(pb::value::Kind::Bytes(bytes)),
                    })?;
                    (value, None)
                }
                gw::put::Kind::Removed(pb::Removed {}) => (Value::Removed, None),
                gw::put::Kind::Contents(put) => {
                    let (whole, sha256) = contents::take(gateway, put.size, || match next() {
                        Ok(Some(gw::write_records_request::Kind::Piece(piece))) => Ok(Some(piece)),
                        Ok(Some(gw::write_records_request::Kind::Writes(_))) => {
                            Err("a page came amid the contents".to_owned())
                        }
                        Ok(None) => Ok(None),
                        Err(status) => Err(status.message().to_owned()),
                    })
                    .map_err(|why| Status::invalid_argument(format!("contents: {why}")))?;
                    let value = Value::Contents {
                        sha256,
                        size: put.size,
                        executable: put.executable,
                    };
                    (value, Some(whole))
                }
            };
            writings.push(Writing {
                key,
                value,
                contents: whole,
                changed: None,
                over: Over::Held,
            });
        }
        if page.last {
            return gateway
                .write_records(writings)
                .map_err(|failure| refusal(&failure));
        }
    }
}

/// `records` as pages of at most [`PAGE`] each, none for none.
pub fn pages(records: &[Record]) -> impl Iterator<Item = Vec<pb::Record>> + use<> {
    let pages: Vec<Vec<pb::Record>> = (records.chunks(PAGE))
        .map(|page| page.iter().cloned().map(Into::into).collect())
        .collect();
    pages.into_iter()
}
