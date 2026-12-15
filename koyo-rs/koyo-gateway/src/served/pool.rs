//! `koyo.pool.v1.PoolService` on a connection to the front door (DESIGN 1.3, 2.2), made for the
//! peer its handshake proved. A member calls any of it; a stranger, `Join` alone, once, and its
//! connection ends after that call: a joiner that got in dials again, as a member. Anything else a
//! stranger calls is refused `PERMISSION_DENIED` `ERROR_CODE_NOT_IN_POOL`.

use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;

use koyo_gateway_control::DeviceId;
use koyo_gateway_control::update::Request as Asked;
use koyo_pool_api::contents::Sha256;
use koyo_pool_api::convert::{self, refusal};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_server::PoolService;
use koyo_rpc::call::Invalid;
use koyo_rpc::tls::Peer;
use tokio::sync::Notify;
use tokio_stream::Stream;
use tonic::{Request, Response, Status, Streaming};

use super::{exchange, join};
use crate::contents::{self, Said};
use crate::gateway::Gateway;
use crate::updating;

type Answer<T> = Result<Response<T>, Status>;
type Answers<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// The pool's service for one connection's peer.
pub struct Served {
    pub gateway: Arc<Gateway>,
    /// Who's at the other end: the key its handshake proved, and the session's exporter.
    pub peer: Peer,
    /// Where it called from, which a code counts its tries by.
    pub source: IpAddr,
    /// Whether it was a member as its connection was taken.
    pub member: bool,
    /// Ends its connection: a stranger's, once its `Join` ended.
    pub ends: Arc<Notify>,
}

impl Served {
    fn device(&self) -> DeviceId {
        DeviceId::from_bytes(self.peer.key)
    }

    /// The caller, which must be a member, and still be one.
    fn member(&self) -> Result<DeviceId, Status> {
        let device = self.device();
        if self.member && self.gateway.is_member(&device) {
            return Ok(device);
        }
        let stranger = "This device isn't in the pool: it may only join.";
        Err(refusal(&Failure::new(ErrorCode::NotInPool, stranger)))
    }
}

#[tonic::async_trait]
impl PoolService for Served {
    type ExchangeStream = exchange::Answers;
    type JoinStream = Answers<pb::JoinResponse>;
    type ReadContentsStream = Answers<pb::ReadContentsResponse>;
    type UpdateStream = Answers<pb::UpdateResponse>;

    async fn exchange(
        &self,
        request: Request<Streaming<pb::ExchangeRequest>>,
    ) -> Answer<Self::ExchangeStream> {
        let peer = self.member()?;
        exchange::serve(&self.gateway, peer, request.into_inner())
            .await
            .map(Response::new)
    }

    async fn join(&self, request: Request<Streaming<pb::JoinRequest>>) -> Answer<Self::JoinStream> {
        let answers = join::host(
            &self.gateway,
            (self.peer, self.source),
            request.into_inner(),
            (!self.member).then(|| Arc::clone(&self.ends)),
        );
        Ok(Response::new(Box::pin(answers)))
    }

    async fn remove_device(
        &self,
        request: Request<pb::RemoveDeviceRequest>,
    ) -> Answer<pb::RemoveDeviceResponse> {
        self.member()?;
        let device = convert::device(&request.into_inner().device)?;
        let removing = Arc::clone(&self.gateway);
        let removed = koyo_rpc::call::blocking(move || removing.remove(device)).await?;
        removed.map_err(|failure| refusal(&failure))?;
        Ok(Response::new(pb::RemoveDeviceResponse {
            pool: Some(self.gateway.pool().into()),
        }))
    }

    async fn read_contents(
        &self,
        request: Request<pb::ReadContentsRequest>,
    ) -> Answer<Self::ReadContentsStream> {
        self.member()?;
        let sha256 = sha256(&request.into_inner().sha256)?;
        let pieces = contents::pieces(&self.gateway, sha256, |said| {
            let kind = match said {
                Said::Size(size) => pb::read_contents_response::Kind::Size(size),
                Said::Piece(piece) => pb::read_contents_response::Kind::Piece(piece),
            };
            pb::ReadContentsResponse { kind: Some(kind) }
        })?;
        Ok(Response::new(Box::pin(pieces)))
    }

    async fn update(&self, request: Request<pb::UpdateRequest>) -> Answer<Self::UpdateStream> {
        let member = self.member()?;
        let asked = Asked::try_from(request.into_inner())?;
        let said = updating::start(&self.gateway, &member.to_string(), asked)?;
        Ok(Response::new(Box::pin(said)))
    }
}

/// The SHA-256 `bytes` are.
pub fn sha256(bytes: &[u8]) -> Result<Sha256, Status> {
    let fixed = <[u8; 32]>::try_from(bytes)
        .map_err(|wrong| Invalid(format!("a SHA-256 of {} bytes: {wrong}", bytes.len())))?;
    Ok(Sha256::from_bytes(fixed))
}
