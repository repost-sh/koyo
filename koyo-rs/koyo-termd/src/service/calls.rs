//! Each call of the service, its message made the daemon's request and its answer the wire's.

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::TerminalService;
use koyo_rpc::call::required;
use koyo_term_control::convert::{log_from, log_kind, pin_cells};
use koyo_term_control::{Handle, OpenRequest, Program, SendRequest, WaitRequest};
use tonic::{Request, Response, Status, Streaming};

use super::Service;
use crate::connection::Events;
use crate::outbound::LaneStream;
use crate::request::{Reply, RequestBody};

type Answer<T> = Result<Response<T>, Status>;

impl Service {
    /// Carries out what `request`'s session asks: `body` makes the request of its message and
    /// the reply to it.
    async fn call<M, T: Send + 'static>(
        &self,
        request: Request<M>,
        body: impl FnOnce(M, Reply<T>) -> Result<RequestBody, Status>,
    ) -> Result<T, Status> {
        let client = self.client(&request)?;
        let message = request.into_inner();
        self.ask(client, |reply| body(message, reply)).await
    }
}

#[tonic::async_trait]
impl TerminalService for Service {
    type WatchStream = Events;
    type AttachStream = LaneStream;

    async fn watch(&self, request: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        Ok(Response::new(self.session(request)?))
    }

    async fn attach(
        &self,
        request: Request<Streaming<pb::AttachRequest>>,
    ) -> Answer<Self::AttachStream> {
        Ok(Response::new(self.show(request).await?))
    }

    async fn list_terminals(
        &self,
        request: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        let terminals = self.call(request, |list: pb::ListTerminalsRequest, reply| {
            let worktree = list.worktree.map(TryInto::try_into).transpose()?;
            Ok(RequestBody::ListTerminals { worktree, reply })
        })
        .await?;
        Ok(Response::new(pb::ListTerminalsResponse {
            terminals: terminals.into_iter().map(Into::into).collect(),
        }))
    }

    async fn get_terminal(
        &self,
        request: Request<pb::GetTerminalRequest>,
    ) -> Answer<pb::GetTerminalResponse> {
        let found = self
            .call(request, |get: pb::GetTerminalRequest, reply| {
                Ok(RequestBody::GetTerminal {
                    handle: Handle(get.handle),
                    reply,
                })
            })
            .await?;
        Ok(Response::new(found.into()))
    }

    async fn open(&self, request: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        let opened = self.call(request, |open: pb::OpenRequest, reply| {
            let open = OpenRequest::try_from(open)?;
            Ok(RequestBody::Open { open, reply })
        })
        .await?;
        Ok(Response::new(pb::OpenResponse {
            terminal: Some(opened.into()),
        }))
    }

    async fn respawn(&self, request: Request<pb::RespawnRequest>) -> Answer<pb::RespawnResponse> {
        let run = self
            .call(request, |respawn: pb::RespawnRequest, reply| {
                Ok(RequestBody::Respawn {
                    handle: Handle(respawn.handle),
                    program: respawn.program.map(Program::try_from).transpose()?,
                    close_after_exit: respawn.close_after_exit.into(),
                    reply,
                })
            })
            .await?;
        Ok(Response::new(pb::RespawnResponse {
            terminal: Some(run.into()),
        }))
    }

    async fn pin(&self, request: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        let (size, pinned) = self.call(request, |pin: pb::PinRequest, reply| {
            Ok(RequestBody::Pin {
                handle: Handle(pin.handle),
                cells: pin.cells.map(pin_cells).transpose()?,
                reply,
            })
        })
        .await?;
        Ok(Response::new(pb::PinResponse {
            size: Some(size.into()),
            pinned: pinned.as_ref().map(Into::into),
        }))
    }

    async fn wait(&self, request: Request<pb::WaitRequest>) -> Answer<pb::WaitResponse> {
        let waited = self
            .call(request, |wait: pb::WaitRequest, reply| {
                let wait = WaitRequest::try_from(wait)?;
                Ok(RequestBody::Wait { wait, reply })
            })
            .await?;
        Ok(Response::new(waited.into()))
    }

    async fn close(&self, request: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        self.call(request, |close: pb::CloseRequest, reply| {
            let handle = Handle(close.handle);
            Ok(RequestBody::Close { handle, reply })
        })
        .await?;
        Ok(Response::new(pb::CloseResponse {}))
    }

    async fn claim(&self, request: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        let control = self.call(request, |claim: pb::ClaimRequest, reply| {
            let handle = Handle(claim.handle);
            Ok(RequestBody::Claim { handle, reply })
        })
        .await?;
        Ok(Response::new(pb::ClaimResponse {
            control: Some((&control).into()),
        }))
    }

    async fn release(&self, request: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        let control = self.call(request, |release: pb::ReleaseRequest, reply| {
            let handle = Handle(release.handle);
            Ok(RequestBody::Release { handle, reply })
        })
        .await?;
        Ok(Response::new(pb::ReleaseResponse {
            control: Some((&control).into()),
        }))
    }

    async fn send(&self, request: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        let bytes = self.call(request, |send: pb::SendRequest, reply| {
            let send = SendRequest::from(send);
            Ok(RequestBody::Send { send, reply })
        })
        .await?;
        Ok(Response::new(pb::SendResponse { bytes }))
    }

    async fn read_screen(
        &self,
        request: Request<pb::ReadScreenRequest>,
    ) -> Answer<pb::ReadScreenResponse> {
        Ok(Response::new(self.call(request, |read: pb::ReadScreenRequest, reply| {
            let handle = Handle(read.handle);
            Ok(RequestBody::ReadScreen { handle, reply })
        }).await?.into()))
    }

    async fn read_stream(
        &self,
        request: Request<pb::ReadStreamRequest>,
    ) -> Answer<pb::ReadStreamResponse> {
        Ok(Response::new(self.call(request, |read: pb::ReadStreamRequest, reply| {
            Ok(RequestBody::ReadStream {
                handle: Handle(read.handle),
                since: read.since,
                max_bytes: read.max_bytes,
                reply,
            })
        }).await?.into()))
    }

    async fn set_theme(
        &self,
        request: Request<pb::SetThemeRequest>,
    ) -> Answer<pb::SetThemeResponse> {
        self.call(request, |set: pb::SetThemeRequest, reply| {
            let theme = required(set.theme, "theme")?.try_into()?;
            Ok(RequestBody::Theme { theme, reply })
        })
        .await?;
        Ok(Response::new(pb::SetThemeResponse {}))
    }

    async fn read_log(&self, request: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        Ok(Response::new(self.call(request, |read: pb::ReadLogRequest, reply| {
            Ok(RequestBody::ReadLog {
                handle: Handle(read.handle),
                kind: log_kind(read.kind)?,
                from: log_from(read.from)?,
                max_bytes: read.max_bytes,
                reply,
            })
        }).await?.into()))
    }

    async fn shutdown(&self, request: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        self.call(request, |_, reply| Ok(RequestBody::Shutdown(reply))).await?;
        Ok(Response::new(pb::ShutdownResponse {}))
    }
}
