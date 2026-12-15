//! Joining with a code (DESIGN 3.4), this phone the joiner: it dials the code's address pinning
//! no key, as it has none to pin yet, and runs the joiner's half of `PoolService.Join` there with
//! its own key (`koyo_pool_api::joining`), sending the host its own entry once the host proved the
//! code. The host's pool comes back holding the host's own entry under the key its certificate
//! proved, which the phone pins from then on: the connection the join ran on ends with it, as a
//! stranger's does, and the phone dials the host again as a member. A join takes
//! [`JOIN_WITHIN`] at most.

use std::net::{IpAddr, SocketAddr};

use koyo_pool_api::joining::{self, JOIN_WITHIN, JoinError, Joined, Session};
use koyo_pool_api::{DeviceId, JoinCode};
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::call::deadline;
use koyo_rpc::tls::{self, DialError, Expect};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::error::PhoneError;
use crate::host;
use crate::shared::Shared;

/// Joins the pool of the host at `code`'s address with its secret: the host's key, and what the
/// join came to.
pub fn join(shared: &Shared, code: &JoinCode) -> Result<(DeviceId, Joined), PhoneError> {
    let runtime = koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))?;
    let address = code.address;
    runtime.block_on(async {
        let dialed = (tls::dial(address, &shared.identity, Expect::Any).await).map_err(
            |error| match error {
                DialError::Revoked => PhoneError::Refused(host::removed()),
                other => unreached(address, other.to_string()),
            },
        )?;
        let host = DeviceId::from_bytes(dialed.peer);
        let session = Session {
            joiner: shared.device(),
            host,
            exporter: dialed.exporter,
        };
        let (requests, asked) = mpsc::channel(4);
        let mut client = PoolServiceClient::new(dialed.channel);
        let calling = deadline(ReceiverStream::new(asked), JOIN_WITHIN);
        let answered = (client.join(calling).await)
            .map_err(|status| unreached(address, status.message().to_owned()))?;
        let pool = shared.own_pool();
        let admits = |_: IpAddr| true;
        let joined = joining::join(
            &session,
            code.secret,
            pool,
            &admits,
            requests,
            answered.into_inner(),
        );
        match joined.await {
            Ok(joined) => Ok((host, joined)),
            Err(JoinError::Refused(failure)) => Err(PhoneError::Refused(failure)),
            Err(JoinError::BadProof) => Err(PhoneError::BadProof),
            Err(JoinError::Ended(status)) => Err(unreached(address, status.message().to_owned())),
            Err(other @ (JoinError::NotTheHost | JoinError::Invalid(_))) => {
                Err(PhoneError::Failed(other.to_string()))
            }
        }
    })
}

/// Nothing answered at `address` as a gateway does, or it went before the join ended.
fn unreached(address: SocketAddr, detail: String) -> PhoneError {
    PhoneError::Unreachable { address, detail }
}
