//! `koyo.gateway.v1.GatewayService` on the gateway's own socket (DESIGN 2.2): how this user's
//! processes work it, follow its state, join another's pool and write, read and follow the pool's
//! records. Every call comes from this machine's user. A request that ends the daemon, `Shutdown`
//! or removing this very device, is answered before it acts, as the daemon can't answer once it's
//! gone. The workspace service opens and closes the doors of this machine's containers on it
//! (`crate::doors`).

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use koyo_gateway_control::{Kind, Secret};
use koyo_pool_api::convert::{self, refusal};
use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::gateway_service_server::GatewayService;
use koyo_rpc::call::Invalid;
use tokio::sync::mpsc;
use tokio_stream::wrappers::{ReceiverStream, WatchStream};
use tokio_stream::{Stream, StreamExt as _};
use tonic::{Request, Response, Status, Streaming};

use super::join;
use super::pool::sha256;
use super::records;
use crate::contents::{self, Said};
use crate::doors::Doors;
use crate::gateway::{Event, Gateway};

type Answer<T> = Result<Response<T>, Status>;
type Answers<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

/// The gateway's own service.
pub struct Local {
    pub gateway: Arc<Gateway>,
}

#[tonic::async_trait]
impl GatewayService for Local {
    type FollowGatewayStream = Answers<gw::FollowGatewayResponse>;
    type WriteRecordsStream = Answers<gw::WriteRecordsResponse>;
    type ListRecordsStream = Answers<gw::ListRecordsResponse>;
    type FollowRecordsStream = Answers<gw::FollowRecordsResponse>;
    type ReadContentsStream = Answers<gw::ReadContentsResponse>;

    async fn get_status(&self, _: Request<gw::GetStatusRequest>) -> Answer<gw::GetStatusResponse> {
        Ok(Response::new(gw::GetStatusResponse {
            status: Some(self.gateway.status().into()),
        }))
    }

    async fn follow_gateway(
        &self,
        _: Request<gw::FollowGatewayRequest>,
    ) -> Answer<Self::FollowGatewayStream> {
        let mut last = None;
        let snapshots = WatchStream::new(self.gateway.feed.follow()).filter_map(move |snapshot| {
            let snapshot = snapshot?;
            if last.as_ref() == Some(&snapshot) {
                return None;
            }
            last = Some(snapshot.clone());
            Some(Ok(snapshot.into()))
        });
        Ok(Response::new(Box::pin(snapshots)))
    }

    async fn mint_code(
        &self,
        request: Request<gw::MintCodeRequest>,
    ) -> Answer<gw::MintCodeResponse> {
        let lifetime = Duration::from_millis(request.into_inner().lifetime_ms);
        let code = self
            .gateway
            .mint(lifetime)
            .map_err(|failure| refusal(&failure))?;
        Ok(Response::new(gw::MintCodeResponse {
            code: Some(code.into()),
        }))
    }

    async fn join_pool(
        &self,
        request: Request<gw::JoinPoolRequest>,
    ) -> Answer<gw::JoinPoolResponse> {
        let request = request.into_inner();
        let address: SocketAddr = convert::address(&request.address)?;
        let secret: Secret = (request.secret.parse()).map_err(Invalid)?;
        let joined = join::join(&self.gateway, address, secret, request.follows).await;
        let joined = joined.map_err(|failure| refusal(&failure))?;
        Ok(Response::new(gw::JoinPoolResponse {
            members: u32::try_from(joined.members).unwrap_or(u32::MAX),
            joined: joined.joined,
        }))
    }

    async fn list_members(
        &self,
        _: Request<gw::ListMembersRequest>,
    ) -> Answer<gw::ListMembersResponse> {
        Ok(Response::new(gw::ListMembersResponse {
            members: self.gateway.members().into_iter().map(Into::into).collect(),
        }))
    }

    async fn remove_device(
        &self,
        request: Request<gw::RemoveDeviceRequest>,
    ) -> Answer<gw::RemoveDeviceResponse> {
        let device = convert::device(&request.into_inner().device)?;
        let gateway = Arc::clone(&self.gateway);
        if device == gateway.device() {
            tokio::task::spawn_blocking(move || gateway.removed_self());
            return Ok(Response::new(gw::RemoveDeviceResponse {}));
        }
        let removed = koyo_rpc::call::blocking(move || gateway.remove(device)).await?;
        removed.map_err(|failure| refusal(&failure))?;
        Ok(Response::new(gw::RemoveDeviceResponse {}))
    }

    async fn set_stay_awake(
        &self,
        request: Request<gw::SetStayAwakeRequest>,
    ) -> Answer<gw::SetStayAwakeResponse> {
        let on = request.into_inner().on;
        let gateway = Arc::clone(&self.gateway);
        let set = koyo_rpc::call::blocking(move || gateway.set_stay_awake(on)).await?;
        set.map_err(|failure| refusal(&failure))?;
        Ok(Response::new(gw::SetStayAwakeResponse {}))
    }

    async fn write_records(
        &self,
        request: Request<Streaming<gw::WriteRecordsRequest>>,
    ) -> Answer<Self::WriteRecordsStream> {
        let gateway = Arc::clone(&self.gateway);
        let mut writes = request.into_inner();
        let held =
            koyo_rpc::call::blocking(move || records::write(&gateway, &mut writes)).await??;
        let pages = records::pages(&held).map(|records| Ok(gw::WriteRecordsResponse { records }));
        Ok(Response::new(Box::pin(tokio_stream::iter(pages))))
    }

    async fn list_records(
        &self,
        request: Request<gw::ListRecordsRequest>,
    ) -> Answer<Self::ListRecordsStream> {
        let kind: Kind = (request.into_inner().kind.parse()).map_err(Invalid)?;
        let held = self.gateway.records_of(&kind);
        let pages = records::pages(&held).map(|records| Ok(gw::ListRecordsResponse { records }));
        Ok(Response::new(Box::pin(tokio_stream::iter(pages))))
    }

    async fn follow_records(
        &self,
        request: Request<gw::FollowRecordsRequest>,
    ) -> Answer<Self::FollowRecordsStream> {
        let kinds = (request.into_inner().kinds.into_iter())
            .map(|kind| kind.parse::<Kind>().map_err(Invalid))
            .collect::<Result<_, _>>()?;
        let (client, told) = mpsc::channel(16);
        self.gateway.follow_records_for(kinds, client);
        Ok(Response::new(Box::pin(ReceiverStream::new(told))))
    }

    async fn read_contents(
        &self,
        request: Request<gw::ReadContentsRequest>,
    ) -> Answer<Self::ReadContentsStream> {
        let sha256 = sha256(&request.into_inner().sha256)?;
        let pieces = contents::pieces(&self.gateway, sha256, |said| {
            let kind = match said {
                Said::Size(size) => gw::read_contents_response::Kind::Size(size),
                Said::Piece(piece) => gw::read_contents_response::Kind::Piece(piece),
            };
            gw::ReadContentsResponse { kind: Some(kind) }
        })?;
        Ok(Response::new(Box::pin(pieces)))
    }

    async fn open_door(
        &self,
        request: Request<gw::OpenDoorRequest>,
    ) -> Answer<gw::OpenDoorResponse> {
        Doors::open(&self.gateway, &request.into_inner().container).await?;
        Ok(Response::new(gw::OpenDoorResponse {}))
    }

    async fn close_door(
        &self,
        request: Request<gw::CloseDoorRequest>,
    ) -> Answer<gw::CloseDoorResponse> {
        Doors::close(&self.gateway, &request.into_inner().container).await?;
        Ok(Response::new(gw::CloseDoorResponse {}))
    }

    async fn shutdown(&self, _: Request<gw::ShutdownRequest>) -> Answer<gw::ShutdownResponse> {
        log::info!("asked to stop");
        self.gateway.send(Event::Stop);
        Ok(Response::new(gw::ShutdownResponse {}))
    }
}
