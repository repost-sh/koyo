//! Asking another host of the pool to update (`koyo.pool.v1.PoolService.Update`): through this
//! machine's gateway's hosts socket, which passes the call on over its own connection to that host
//! (`koyo_rpc::channel::to_host`), so no process but the gateway holds the device's key. The call
//! is answered within [`CALL_WITHIN`]; its steps then take as long as they take, a download among
//! them, and the stream says each as it comes.

use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::channel::Pipe;
use tonic::Streaming;

use super::client::{CALL_WITHIN, runtime, unread};
use crate::convert::refused;
use crate::device::DeviceId;
use crate::failure::{ErrorCode, Failure};
use crate::update::{Heard, Request};

/// What a host asked to update says, as [`update`] hears it: each step it takes, then how it
/// ended, until the stream ends, the host done or its gateway restarted into the build, or after
/// the one failure that ended it.
#[derive(Debug)]
pub struct Updating {
    /// `None` once the stream ended.
    stream: Option<Streaming<pb::UpdateResponse>>,
}

impl Iterator for Updating {
    type Item = Result<Heard, Failure>;

    fn next(&mut self) -> Option<Result<Heard, Failure>> {
        let stream = self.stream.as_mut()?;
        let heard = match runtime() {
            Ok(runtime) => runtime.block_on(stream.message()),
            Err(failure) => {
                self.stream = None;
                return Some(Err(failure));
            }
        };
        match heard {
            Ok(Some(message)) => Some(Heard::try_from(message).map_err(|why| unread(&why))),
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

/// Asks `host` to update as `request` says, through `hosts`, a connection to this machine's
/// gateway's hosts socket: what it says, as it says it.
pub fn update(
    hosts: impl Into<Pipe>,
    host: DeviceId,
    request: Request,
) -> Result<Updating, Failure> {
    let hosts = hosts.into();
    let asked = pb::UpdateRequest::from(request);
    let answered = runtime()?.block_on(async move {
        koyo_rpc::call::within(CALL_WITHIN, async move {
            let (channel, _ended) = koyo_rpc::channel::to_host(hosts, host.as_bytes())
                .await
                .map_err(|error| {
                    Failure::new(
                        ErrorCode::Internal,
                        format!("this machine's gateway can't be reached: {error}"),
                    )
                })?;
            let answer = PoolServiceClient::new(channel).update(asked).await;
            answer.map_err(|status| refused(&status))
        })
        .await
    });
    let answer = answered.map_err(|_late| {
        Failure::new(
            ErrorCode::Internal,
            format!("the update wasn't answered within {CALL_WITHIN:?}"),
        )
    })??;
    Ok(Updating {
        stream: Some(answer.into_inner()),
    })
}
