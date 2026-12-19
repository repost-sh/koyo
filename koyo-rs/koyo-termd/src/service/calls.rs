//! Each call of the service, its message made the daemon's request and its answer the wire's.

use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::TerminalService;
use koyo_rpc::call::required;
use koyo_term_control::convert::{log_from, log_kind, pin_cells, signal, status};
use koyo_term_control::{Handle, OpenRequest, SendRequest};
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

    async fn list_worktrees(
        &self,
        request: Request<pb::ListWorktreesRequest>,
    ) -> Answer<pb::ListWorktreesResponse> {
        let listed = |_, reply| Ok(RequestBody::ListWorktrees(reply));
        let worktrees = self.call(request, listed).await?;
        Ok(Response::new(pb::ListWorktreesResponse {
            worktrees: worktrees.iter().map(Into::into).collect(),
        }))
    }

    async fn list_terminals(
        &self,
        request: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        let terminals = self.call(request, |list: pb::ListTerminalsRequest, reply| {
            let wanted: Vec<_> = list.status.into_iter().map(status).collect();
            Ok(RequestBody::ListTerminals {
                worktree: list.worktree.map(TryInto::try_into).transpose()?,
                status: (!wanted.is_empty()).then_some(wanted),
                reply,
            })
        })
        .await?;
        Ok(Response::new(pb::ListTerminalsResponse {
            terminals: terminals.into_iter().map(Into::into).collect(),
        }))
    }

    async fn open(&self, request: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        let opened = self.call(request, |open: pb::OpenRequest, reply| {
            let open = OpenRequest::try_from(open)?;
            Ok(RequestBody::Open { open, reply })
        })
        .await?;
        Ok(Response::new(pb::OpenResponse {
            terminal: Some(opened.terminal.into()),
            existed: opened.existed,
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

    async fn rename(&self, request: Request<pb::RenameRequest>) -> Answer<pb::RenameResponse> {
        self.call(request, |rename: pb::RenameRequest, reply| {
            Ok(RequestBody::Rename {
                handle: Handle(rename.handle),
                name: rename.name,
                title: rename.title,
                labels: (rename.labels).map(|labels| labels.labels.into_iter().collect()),
                reply,
            })
        })
        .await?;
        Ok(Response::new(pb::RenameResponse {}))
    }

    async fn signal(&self, request: Request<pb::SignalRequest>) -> Answer<pb::SignalResponse> {
        self.call(request, |sent: pb::SignalRequest, reply| {
            Ok(RequestBody::Signal {
                handle: Handle(sent.handle),
                signal: signal(sent.signal)?,
                reply,
            })
        })
        .await?;
        Ok(Response::new(pb::SignalResponse {}))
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
            Ok(RequestBody::Claim {
                handle: Handle(claim.handle),
                takeover: claim.takeover,
                reason: claim.reason,
                reply,
            })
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

    async fn renew(&self, request: Request<pb::RenewRequest>) -> Answer<pb::RenewResponse> {
        let control = self.call(request, |renew: pb::RenewRequest, reply| {
            let handle = Handle(renew.handle);
            Ok(RequestBody::Renew { handle, reply })
        })
        .await?;
        Ok(Response::new(pb::RenewResponse {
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

    async fn read_screenshot(
        &self,
        request: Request<pb::ReadScreenshotRequest>,
    ) -> Answer<pb::ReadScreenshotResponse> {
        let png = self.call(request, |read: pb::ReadScreenshotRequest, reply| {
            Ok(RequestBody::ReadScreenshot {
                handle: Handle(read.handle),
                path: read.path,
                reply,
            })
        })
        .await?;
        Ok(Response::new(pb::ReadScreenshotResponse { png: png.into() }))
    }

    async fn get_diagnostics(
        &self,
        request: Request<pb::GetDiagnosticsRequest>,
    ) -> Answer<pb::GetDiagnosticsResponse> {
        Ok(Response::new(self.call(request, |read: pb::GetDiagnosticsRequest, reply| {
            let log_bytes = read.log_bytes;
            Ok(RequestBody::Diagnostics { log_bytes, reply })
        }).await?.into()))
    }

    async fn shutdown(&self, request: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        self.call(request, |_, reply| Ok(RequestBody::Shutdown(reply))).await?;
        Ok(Response::new(pb::ShutdownResponse {}))
    }
}
