//! Joining with a code (DESIGN 3), both ends of `PoolService.Join` on the gateway, by SPAKE2 bound
//! to the TLS session it runs in (`koyo_pool_api::joining`). The host's ([`host`]): the joiner's
//! run is a try of the code this gateway shows, counted by where it comes from, spent once the
//! joiner proves it; the joiner's pool is then taken in, and the feed says the code admitted it.
//! The joiner's ([`join`], `GatewayService.JoinPool`): it dials the code's address pinning no key,
//! runs its half there, takes in the host's pool, pinning the host's key from then on, records
//! that it follows the host when asked to, and calls the host again as a member. A join takes
//! [`JOIN_WITHIN`] at most, either end.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use koyo_gateway_control::{DeviceId, Secret};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::joining::{self, Attempt, JOIN_WITHIN, JoinError, Joined, Session};
use koyo_pool_api::local::CodeId;
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::tls::{self, DialError, Expect, Peer};
use parking_lot::Mutex;
use tokio::sync::{Notify, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Status, Streaming};

use crate::follows;
use crate::front::out::Out;
use crate::gateway::Gateway;

/// A code spent by a join: its id, and when its lifetime ends.
type Spent = Arc<Mutex<Option<(CodeId, Instant)>>>;

/// The host's half of the join `requests` runs, with the peer the session proved, calling from
/// `source`: its answers, in order, then what refused it. Once the call ended, `ends` ends a
/// stranger's connection.
pub fn host(
    gateway: &Arc<Gateway>,
    (peer, source): (Peer, IpAddr),
    requests: Streaming<pb::JoinRequest>,
    ends: Option<Arc<Notify>>,
) -> ReceiverStream<Result<pb::JoinResponse, Status>> {
    let session = Session {
        joiner: DeviceId::from_bytes(peer.key),
        host: gateway.device(),
        exporter: peer.exporter,
    };
    let (answers, answering) = mpsc::channel(4);
    let gateway = Arc::clone(gateway);
    tokio::spawn(async move {
        let spent = Spent::default();
        let trying = Arc::clone(&gateway);
        let start = || {
            let (id, secret) = trying.try_code(source)?;
            let (ended, spending) = (Arc::clone(&trying), Arc::clone(&spent));
            Some(Attempt::new(secret, move |right| {
                if let Some(until) = ended.tried(id, right) {
                    *spending.lock() = Some((id, until));
                }
            }))
        };
        let taking = Arc::clone(&gateway);
        let take_in = |pool| tokio::task::block_in_place(|| taking.joined(session.joiner, &pool));
        let admits = |ip| gateway.admits(ip);
        let hosting = joining::host(&session, start, take_in, &admits, requests, &answers);
        match tokio::time::timeout(JOIN_WITHIN, hosting).await {
            Ok(Ok(joined)) => {
                if let Some((code, until)) = spent.lock().take() {
                    gateway.admitted(code, until, session.joiner, joined.joined);
                }
            }
            Ok(Err(status)) => {
                log::info!(
                    "{} from {source} didn't join: {}",
                    session.joiner,
                    status.message()
                );
            }
            Err(_late) => {
                let late = format!("A join takes {JOIN_WITHIN:?} at most.");
                let _gone = answers.send(Err(Status::deadline_exceeded(late))).await;
            }
        }
        if let Some(ends) = ends {
            ends.notify_one();
        }
    });
    ReceiverStream::new(answering)
}

/// What a join this gateway made came to: how many members the pool has now, and whether this
/// device joined with the code rather than being a member already.
pub struct JoinedPool {
    pub members: usize,
    pub joined: bool,
}

/// Joins the pool of the gateway at `address` with the code `secret`, this gateway as the
/// joiner, recording that this device follows the host if it `follows`.
pub async fn join(
    gateway: &Arc<Gateway>,
    address: SocketAddr,
    secret: Secret,
    follows: bool,
) -> Result<JoinedPool, Failure> {
    if gateway.network.is_none() {
        return Err(Failure::new(ErrorCode::Off, "Remote access is off here."));
    }
    let joining = tokio::time::timeout(JOIN_WITHIN, run(gateway, address, secret)).await;
    let (host, joined) =
        joining.map_err(|_late| unreached(address, "the join took too long"))??;
    let taking = Arc::clone(gateway);
    let took = koyo_rpc::call::blocking(move || {
        taking.took_join(host, &joined)?;
        if follows {
            let writing = follows::writing(taking.device(), host)
                .map_err(|error| Failure::new(ErrorCode::Internal, error))?;
            taking.write_records(vec![writing])?;
        }
        Ok::<_, Failure>(joined.joined)
    })
    .await;
    let joined = took.map_err(|status| Failure::new(ErrorCode::Internal, status.message()))??;
    Out::keep(gateway, &[host]);
    Ok(JoinedPool {
        members: gateway.pool().members().count(),
        joined,
    })
}

/// The joiner's half at `address`: the host's key, and what the join came to.
async fn run(
    gateway: &Gateway,
    address: SocketAddr,
    secret: Secret,
) -> Result<(DeviceId, Joined), Failure> {
    let dialed =
        (tls::dial(address, &gateway.identity, Expect::Any).await).map_err(
            |error| match error {
                DialError::Revoked => Failure::new(
                    ErrorCode::NotInPool,
                    "The host at that address removed this device from its pool.",
                ),
                other => unreached(address, &other.to_string()),
            },
        )?;
    let host = DeviceId::from_bytes(dialed.peer);
    let session = Session {
        joiner: gateway.device(),
        host,
        exporter: dialed.exporter,
    };
    let (requests, asked) = mpsc::channel(4);
    let mut client = PoolServiceClient::new(dialed.channel);
    let answered = (client.join(ReceiverStream::new(asked)).await)
        .map_err(|status| unreached(address, status.message()))?;
    let admits = |ip| gateway.admits(ip);
    let pool = gateway.pool();
    let joined = joining::join(
        &session,
        secret,
        pool,
        &admits,
        requests,
        answered.into_inner(),
    );
    match joined.await {
        Ok(joined) => Ok((host, joined)),
        Err(JoinError::Refused(failure)) => Err(failure),
        Err(JoinError::BadProof) => Err(Failure::new(
            ErrorCode::CodeRefused,
            JoinError::BadProof.to_string(),
        )),
        Err(JoinError::Ended(status)) => Err(unreached(address, status.message())),
        Err(other @ (JoinError::NotTheHost | JoinError::Invalid(_))) => {
            Err(Failure::new(ErrorCode::Internal, other.to_string()))
        }
    }
}

/// The failure of a join whose host at `address` couldn't be reached, or went, as `why` says.
fn unreached(address: SocketAddr, why: &str) -> Failure {
    Failure::new(
        ErrorCode::Unreachable { address },
        format!("Can't reach {address}: {why}"),
    )
}
