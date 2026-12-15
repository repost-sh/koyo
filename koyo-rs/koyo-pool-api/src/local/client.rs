//! A blocking client of a gateway's own socket (`koyo.gateway.v1.GatewayService`), over one pipe to
//! it: its machine's processes ask it who this device is and where it listens, the pool's members
//! as it knows them, a code to join by, to join another's pool with one, to remove a device, to
//! keep the Mac awake, to open and close a container's door, and to stop; they write the pool's
//! records, read and follow them, and read the contents they name (`streams`). Each call waits for
//! its answer within [`CALL_WITHIN`], a join within [`JOIN_POOL_WITHIN`], on gRPC's runtime, so
//! it's made where waiting is fine: a thread of the caller's own, never a task of a runtime. A
//! refusal is the gateway's [`Failure`]; the connection's end, or an answer that doesn't read, is
//! the gateway's own failure, in its words.

use std::io;
use std::time::Duration;

use koyo_proto::gateway::v1 as gw;
use koyo_proto::gateway::v1::gateway_service_client::GatewayServiceClient;
use koyo_rpc::call::{Invalid, deadline, required};
use koyo_rpc::channel::Pipe;
use tokio::runtime::Runtime;
use tonic::transport::Channel;

use super::{Code, JoinedPool, Member, Status};
use crate::convert::{key_bytes, refused};
use crate::device::DeviceId;
use crate::failure::{ErrorCode, Failure};
use crate::joining::JOIN_WITHIN;
use crate::secret::JoinCode;

/// How long a call may take: none of these waits on another device.
pub const CALL_WITHIN: Duration = Duration::from_secs(10);

/// How long joining another's pool may take: the join itself, then saving what it brought.
pub const JOIN_POOL_WITHIN: Duration = JOIN_WITHIN.saturating_add(CALL_WITHIN);

/// A client of a gateway's socket. Its clones share its connection.
#[derive(Clone, Debug)]
pub struct Client {
    pub(super) rpc: GatewayServiceClient<Channel>,
}

impl Client {
    /// A client of the gateway at the other end of `pipe`, a connection to its socket, connected
    /// now.
    pub fn on(pipe: impl Into<Pipe>) -> io::Result<Client> {
        let pipe = pipe.into();
        let runtime = koyo_rpc::runtime()?;
        let (channel, _ended) = runtime
            .block_on(koyo_rpc::channel::on(pipe))
            .map_err(io::Error::other)?;
        Ok(Client {
            rpc: GatewayServiceClient::new(channel),
        })
    }

    /// Who this device is, and where its gateway listens.
    pub fn status(&self) -> Result<Status, Failure> {
        let answer = self.call(gw::GetStatusRequest {}, |mut rpc, asked| async move {
            rpc.get_status(asked).await
        })?;
        required(answer.status, "the gateway's status")
            .and_then(Status::try_from)
            .map_err(|invalid| unread(&invalid))
    }

    /// The pool's members, as the gateway knows them.
    pub fn members(&self) -> Result<Vec<Member>, Failure> {
        let answer = self.call(gw::ListMembersRequest {}, |mut rpc, asked| async move {
            rpc.list_members(asked).await
        })?;
        (answer.members.into_iter())
            .map(Member::try_from)
            .collect::<Result<Vec<Member>, Invalid>>()
            .map_err(|invalid| unread(&invalid))
    }

    /// A new code to join the pool by, good for `lifetime`: the code shown before ends.
    pub fn mint_code(&self, lifetime: Duration) -> Result<Code, Failure> {
        let asked = gw::MintCodeRequest {
            lifetime_ms: u64::try_from(lifetime.as_millis()).unwrap_or(u64::MAX),
        };
        let answer = self.call(asked, |mut rpc, asked| async move {
            rpc.mint_code(asked).await
        })?;
        required(answer.code, "the code")
            .and_then(Code::try_from)
            .map_err(|invalid| unread(&invalid))
    }

    /// Joins the pool of the gateway that showed `code`; this machine follows the device that
    /// showed it, as a host it was added to, if `follows`.
    pub fn join_pool(&self, code: JoinCode, follows: bool) -> Result<JoinedPool, Failure> {
        let asked = gw::JoinPoolRequest {
            address: code.address.to_string(),
            secret: code.secret.digits(),
            follows,
        };
        let answer = self.call_within(JOIN_POOL_WITHIN, asked, |mut rpc, asked| async move {
            rpc.join_pool(asked).await
        })?;
        Ok(JoinedPool {
            members: usize::try_from(answer.members).unwrap_or(usize::MAX),
            joined: answer.joined,
        })
    }

    /// Removes `device` from the pool for good.
    pub fn remove_device(&self, device: DeviceId) -> Result<(), Failure> {
        let asked = gw::RemoveDeviceRequest {
            device: key_bytes(&device),
        };
        self.call(asked, |mut rpc, asked| async move {
            rpc.remove_device(asked).await
        })
        .map(drop)
    }

    /// Turns the option to keep the Mac awake while it is plugged in on or off.
    pub fn set_stay_awake(&self, on: bool) -> Result<(), Failure> {
        let asked = gw::SetStayAwakeRequest { on };
        self.call(asked, |mut rpc, asked| async move {
            rpc.set_stay_awake(asked).await
        })
        .map(drop)
    }

    /// Opens the door of the container `name`: the gateway listens on it from now on, and again
    /// each time it starts, until it's closed.
    pub fn open_door(&self, name: &str) -> Result<(), Failure> {
        let asked = gw::OpenDoorRequest {
            container: name.to_owned(),
        };
        self.call(asked, |mut rpc, asked| async move {
            rpc.open_door(asked).await
        })
        .map(drop)
    }

    /// Closes the door of the container `name`: the gateway listens on it no more.
    pub fn close_door(&self, name: &str) -> Result<(), Failure> {
        let asked = gw::CloseDoorRequest {
            container: name.to_owned(),
        };
        self.call(asked, |mut rpc, asked| async move {
            rpc.close_door(asked).await
        })
        .map(drop)
    }

    /// Stops the gateway, once it answered.
    pub fn shutdown(&self) -> Result<(), Failure> {
        self.call(gw::ShutdownRequest {}, |mut rpc, asked| async move {
            rpc.shutdown(asked).await
        })
        .map(drop)
    }

    /// Runs one call with `message` within [`CALL_WITHIN`], and waits for its answer.
    fn call<M, T, F>(
        &self,
        message: M,
        call: impl FnOnce(GatewayServiceClient<Channel>, tonic::Request<M>) -> F,
    ) -> Result<T, Failure>
    where
        F: Future<Output = Result<tonic::Response<T>, tonic::Status>>,
    {
        self.call_within(CALL_WITHIN, message, call)
    }

    /// Runs one call with `message` within `within`, and waits for its answer.
    fn call_within<M, T, F>(
        &self,
        within: Duration,
        message: M,
        call: impl FnOnce(GatewayServiceClient<Channel>, tonic::Request<M>) -> F,
    ) -> Result<T, Failure>
    where
        F: Future<Output = Result<tonic::Response<T>, tonic::Status>>,
    {
        let answered = runtime()?.block_on(call(self.rpc.clone(), deadline(message, within)));
        answered
            .map(tonic::Response::into_inner)
            .map_err(|status| refused(&status))
    }
}

/// gRPC's runtime, or why there's none, as this side's own failure.
pub(super) fn runtime() -> Result<&'static Runtime, Failure> {
    koyo_rpc::runtime()
        .map_err(|error| Failure::new(ErrorCode::Internal, format!("gRPC's runtime: {error}")))
}

/// The failure of an answer this side can't read.
pub(super) fn unread(invalid: &Invalid) -> Failure {
    Failure::new(
        ErrorCode::Internal,
        format!("the gateway answered what this client can't read: {invalid}"),
    )
}
