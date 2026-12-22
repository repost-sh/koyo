//! `PoolService.Exchange` (DESIGN 2.2, 8.4): the pool and its records, both ways, for as long as a
//! connection lasts. Each gateway runs one on its own connection to each host (`front::out`),
//! as the caller ([`call`]), and serves one to each member that calls its front door, a phone
//! among them ([`serve`]); so two gateways in reach of each other carry it twice, and the union
//! merge makes the second copy nothing, as it makes any change heard twice. That leaves no rule
//! for which of two connections stays.
//!
//! The caller says its `Opening` first: its whole pool, and whether it keeps the pool's records,
//! as a gateway does and a phone doesn't. Then each side sends its whole pool, the host's first
//! message being its own; then, where the caller keeps records, each side's whole set of them a
//! page at a time; then each change as it's taken (`front::peers`), and to a phone, each start of
//! this host's app (`app_starts`). A side that keeps no records
//! is sent none, and the records it sends are let go, so a phone is handed none of the secrets
//! among them and is never asked for contents. A merge this gateway can't take, its pool full or
//! the change not saved, ends the exchange it came on, as do records it can't save.

use std::sync::Arc;

use koyo_gateway_control::{DeviceId, Pool, Record};
use koyo_pool_api::convert::refusal;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::call::required;
use koyo_rpc::channel::Ended;
use tokio_stream::{Stream, StreamExt as _};
use tonic::transport::Channel;
use tonic::{Status, Streaming};

use crate::front::peers::Said;
use crate::gateway::Gateway;

/// What the host says on an exchange it serves.
pub type Answers =
    std::pin::Pin<Box<dyn Stream<Item = Result<pb::ExchangeResponse, Status>> + Send>>;

/// The host's half of the exchange `requests` opens, for `peer`, a member: the caller's opening
/// taken in, then what this gateway says, its opening first.
pub async fn serve(
    gateway: &Arc<Gateway>,
    peer: DeviceId,
    mut requests: Streaming<pb::ExchangeRequest>,
) -> Result<Answers, Status> {
    use pb::exchange_request::Kind;
    let Some(Kind::Opening(opening)) = requests.message().await?.and_then(|request| request.kind)
    else {
        return Err(Status::invalid_argument(
            "an exchange opens with the caller's Opening",
        ));
    };
    let keeps_records = opening.keeps_records;
    let pool = required(opening.pool, "the caller's pool")?;
    take(gateway, peer, keeps_records, Said::Pool(pool))
        .await
        .map_err(|failure| refusal(&failure))?;
    let Some((id, queued)) = gateway.exchange_with(peer, keeps_records) else {
        let gone = "This device isn't in the pool: it may only join.";
        return Err(refusal(&Failure::new(ErrorCode::NotInPool, gone)));
    };
    let enlisted = Enlisted {
        gateway: Arc::clone(gateway),
        id,
    };
    tokio::spawn(async move {
        let heard = (requests.map(|request| {
            request.map(|request| match request.kind {
                Some(Kind::Pool(pool)) => Some(Said::Pool(pool)),
                Some(Kind::Records(page)) => Some(Said::Records(page)),
                Some(Kind::Opening(_)) | None => None,
            })
        }))
        .filter_map(Result::transpose);
        listen(&enlisted, (peer, keeps_records), heard).await;
    });
    let opening = tokio_stream::iter(opening_of(gateway, keeps_records).into_iter().map(Ok));
    let answers = opening.chain(queued).map(|said| {
        said.map(|said| {
            let kind = match said {
                Said::Pool(pool) => pb::exchange_response::Kind::Pool(pool),
                Said::Records(page) => pb::exchange_response::Kind::Records(page),
                Said::AppStarted => pb::exchange_response::Kind::AppStarted(pb::AppStarted {}),
            };
            pb::ExchangeResponse { kind: Some(kind) }
        })
    });
    Ok(Box::pin(answers))
}

/// The caller's half, on this gateway's own connection to `host`, `channel`, until the exchange
/// or the connection, which `ended` says the end of, ends.
pub async fn call(gateway: &Arc<Gateway>, host: DeviceId, channel: Channel, ended: Ended) {
    use pb::exchange_request::Kind;
    let Some((id, queued)) = gateway.exchange_with(host, true) else {
        return;
    };
    let enlisted = Enlisted {
        gateway: Arc::clone(gateway),
        id,
    };
    let opening = pb::Opening {
        pool: Some(gateway.pool().into()),
        keeps_records: true,
    };
    let opening = std::iter::once(Kind::Opening(opening)).chain(
        Said::pages(&gateway.records(), true)
            .into_iter()
            .filter_map(request_kind),
    );
    let changes = queued.map_while(Result::ok).filter_map(request_kind);
    let requests = tokio_stream::iter(opening)
        .chain(changes)
        .map(|kind| pb::ExchangeRequest { kind: Some(kind) });
    let mut client = PoolServiceClient::new(channel);
    let answered = tokio::select! {
        answered = client.exchange(requests) => answered,
        () = ended.clone().wait() => return,
    };
    match answered {
        Ok(response) => {
            let heard = (response.into_inner()).map(|response| {
                response.map(|response| match response.kind {
                    Some(pb::exchange_response::Kind::Pool(pool)) => Some(Said::Pool(pool)),
                    Some(pb::exchange_response::Kind::Records(page)) => Some(Said::Records(page)),
                    Some(pb::exchange_response::Kind::AppStarted(_)) => Some(Said::AppStarted),
                    None => None,
                })
            });
            let heard = heard.filter_map(Result::transpose);
            tokio::select! {
                () = listen(&enlisted, (host, true), heard) => {}
                () = ended.wait() => {}
            }
        }
        Err(status) => log::info!("{host} didn't take the exchange: {}", status.message()),
    }
}

/// An exchange kept with a peer, let go of when this is dropped, however it ended.
struct Enlisted {
    gateway: Arc<Gateway>,
    id: u64,
}

impl Drop for Enlisted {
    fn drop(&mut self) {
        self.gateway.peers.forget_exchange(self.id);
    }
}

/// `said` as the caller says it: nothing of its app, which a host alone says.
fn request_kind(said: Said) -> Option<pb::exchange_request::Kind> {
    match said {
        Said::Pool(pool) => Some(pb::exchange_request::Kind::Pool(pool)),
        Said::Records(page) => Some(pb::exchange_request::Kind::Records(page)),
        Said::AppStarted => None,
    }
}

/// What an exchange opens with on this side: the whole pool, then, if the peer keeps them, every
/// record held, a page at a time to the last.
fn opening_of(gateway: &Gateway, keeps_records: bool) -> Vec<Said> {
    let mut opening = vec![Said::pool(&gateway.pool())];
    if keeps_records {
        opening.extend(Said::pages(&gateway.records(), true));
    }
    opening
}

/// Takes in what `peer`, which keeps records or not, says on the exchange `enlisted` until it
/// ends or says what this gateway can't take; then the exchange ends, with why, if it was that.
async fn listen(
    enlisted: &Enlisted,
    (peer, keeps_records): (DeviceId, bool),
    heard: impl Stream<Item = Result<Said, Status>>,
) {
    let gateway = &enlisted.gateway;
    tokio::pin!(heard);
    while let Some(said) = heard.next().await {
        let said = match said {
            Ok(said) => said,
            Err(status) => {
                log::info!("the exchange with {peer} ended: {}", status.message());
                break;
            }
        };
        if let Err(failure) = take(gateway, peer, keeps_records, said).await {
            log::warn!("ending the exchange with {peer}: {failure}");
            return gateway.peers.fail_exchange(enlisted.id, refusal(&failure));
        }
    }
}

/// Takes in `said`, which `peer` sent, where it may block, as a save does: its records only if
/// it `keeps_records`. That its app started is nothing to a gateway, which follows no app.
async fn take(
    gateway: &Arc<Gateway>,
    peer: DeviceId,
    keeps_records: bool,
    said: Said,
) -> Result<(), Failure> {
    let invalid = |error: koyo_rpc::call::Invalid| {
        Failure::new(
            ErrorCode::Internal,
            format!("{peer} sent what doesn't read: {error}"),
        )
    };
    let gateway = Arc::clone(gateway);
    match said {
        Said::Pool(pool) => {
            let pool = Pool::try_from(pool).map_err(invalid)?;
            let merged = koyo_rpc::call::blocking(move || gateway.merge_from(&pool, peer)).await;
            merged
                .map_err(|status| Failure::new(ErrorCode::Internal, status.message()))?
                .map_err(Failure::from)
        }
        Said::Records(page) if keeps_records => {
            let records = (page.records.into_iter())
                .map(Record::try_from)
                .collect::<Result<Vec<Record>, _>>()
                .map_err(invalid)?;
            let taken = koyo_rpc::call::blocking(move || gateway.take_records(peer, records)).await;
            let unsaved = |error: std::io::Error| {
                Failure::new(
                    ErrorCode::NotSaved,
                    format!("Couldn't save the records: {error}"),
                )
            };
            taken
                .map_err(|status| Failure::new(ErrorCode::Internal, status.message()))?
                .map_err(unsaved)
        }
        Said::Records(_) => {
            log::debug!("{peer} keeps no records and sent some; let them go");
            Ok(())
        }
        Said::AppStarted => Ok(()),
    }
}
