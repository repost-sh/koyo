//! The host's service: each call of `koyo.term.v1.TerminalService` answered from what the host
//! keeps, or, while it's behind, none of them.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};

use crossbeam_channel::Sender;
use futures::channel::mpsc::unbounded;
use futures::{Stream, StreamExt as _};
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_term_api::convert::refusal;
use koyo_term_api::{
    Actor, ErrorCode, Handle, OpenRequest, ProtocolError, Size, TerminalRecord, TerminalSummary,
    Welcome,
};
use tonic::codegen::BoxStream;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::{Request, Response, Status, Streaming};

use super::{RELEASE, State, record};

type Answer<T> = Result<Response<T>, Status>;

/// The service over `state`, which lacks every call while the host is behind.
pub(super) fn served(
    state: &Arc<State>,
) -> InterceptedService<TerminalServiceServer<StandIn>, Lacking> {
    let stand_in = StandIn {
        state: Arc::clone(state),
    };
    TerminalServiceServer::with_interceptor(stand_in, Lacking(Arc::clone(state)))
}

pub(super) struct StandIn {
    state: Arc<State>,
}

/// Answers every call `UNIMPLEMENTED` while the host is behind, as a server lacking it does.
#[derive(Clone)]
pub(super) struct Lacking(Arc<State>);

impl Interceptor for Lacking {
    fn call(&mut self, request: Request<()>) -> Result<Request<()>, Status> {
        if self.0.behind.load(Ordering::Acquire) {
            return Err(Status::unimplemented(
                "the tests' host is of a release before this call",
            ));
        }
        Ok(request)
    }
}

/// A terminal's attach stream: what the host says on it, then nothing until the client lets
/// it go, which the host is told as it's dropped.
pub(super) struct Shown {
    said: BoxStream<pb::AttachResponse>,
    handle: Handle,
    let_go: Sender<Handle>,
}

impl Stream for Shown {
    type Item = Result<pb::AttachResponse, Status>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.said.as_mut().poll_next(cx)
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let _ = self.let_go.send(self.handle.clone());
    }
}

/// A refusal of what the host doesn't do, as the daemon refuses what it doesn't.
fn unsupported(what: &str) -> Status {
    refusal(&ProtocolError::new(
        ErrorCode::Unsupported,
        format!("the tests' host {what}"),
    ))
}

impl StandIn {
    /// Opens the terminal `request` asks for by a fresh handle, once opens aren't held, running
    /// what it asks, the login shell when it names nothing, as the host's would: its shell zsh.
    async fn opened(&self, request: OpenRequest) -> TerminalRecord {
        let runs = (request.program.as_ref())
            .map_or_else(|| "zsh".to_owned(), |program| program.runs("zsh"));
        let account = request.account;
        let _ = self.state.opening.0.send(request);
        let mut holding = self.state.holding.subscribe();
        let _ = holding.wait_for(|held| !*held).await;
        let terminal = TerminalRecord {
            runs,
            account,
            ..record(Handle::generate())
        };
        self.state.terminals.lock().push(terminal.clone());
        self.state.opened.lock().push(terminal.handle.clone());
        terminal
    }

    /// The terminal `handle` the host keeps, as the daemon finds one: one it doesn't is refused.
    fn kept(&self, handle: &Handle) -> Result<TerminalRecord, Status> {
        let terminals = self.state.terminals.lock();
        let found = terminals.iter().find(|record| record.handle == *handle);
        found.cloned().ok_or_else(|| {
            refusal(&ProtocolError::new(
                ErrorCode::TerminalNotFound,
                format!("the tests' host has no terminal {handle}"),
            ))
        })
    }
}

#[tonic::async_trait]
impl TerminalService for StandIn {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = Shown;

    async fn watch(&self, _: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let (tx, rx) = unbounded();
        let session = self.state.next_session.fetch_add(1, Ordering::Relaxed);
        let said = pb::WatchResponse::from(&Welcome {
            session: format!("{session:x}"),
            actor: Actor::system(),
            release: RELEASE.into(),
            daemon_version: self.state.daemon_version.load(Ordering::Acquire),
        });
        let _ = tx.unbounded_send(Ok(said));
        self.state.sessions.lock().push(tx);
        Ok(Response::new(Box::pin(rx)))
    }

    async fn attach(
        &self,
        request: Request<Streaming<pb::AttachRequest>>,
    ) -> Answer<Self::AttachStream> {
        use pb::attach_response::Kind;
        let mut typed = request.into_inner();
        let Some(pb::attach_request::Kind::Start(start)) =
            typed.message().await?.and_then(|first| first.kind)
        else {
            return Err(Status::invalid_argument(
                "an attach's first message names its terminal",
            ));
        };
        let _ = self.state.attaches.send(start.since_offset);
        let _ = self.state.attach_leads.0.send(start.lead);
        if self.state.ended.load(Ordering::Acquire) {
            return Err(refusal(&ProtocolError::new(
                ErrorCode::Exited,
                "the terminal's program ended with the daemon it ran under; open it again with respawn",
            )));
        }
        let handle = Handle(start.handle);
        let offset = start.since_offset.unwrap_or(0);
        let output = self.state.output.lock().clone();
        let from = usize::try_from(offset).map_or(output.len(), |at| at.min(output.len()));
        let attached = pb::Attached {
            terminal: Some(record(handle.clone()).into()),
            offset,
        };
        let output = pb::Output {
            offset,
            data: output[from..].to_vec().into(),
        };
        let said = [Kind::Attached(attached), Kind::Output(output)]
            .map(|kind| Ok(pb::AttachResponse { kind: Some(kind) }));
        let sizes = self.state.sizes.0.clone();
        let leads = self.state.leads.0.clone();
        let led_handle = handle.clone();
        tokio::spawn(async move {
            while let Ok(Some(typed)) = typed.message().await {
                match typed.kind {
                    Some(pb::attach_request::Kind::Resize(size)) => {
                        if let Ok(size) = Size::try_from(size) {
                            let _ = sizes.send(size);
                        }
                    }
                    Some(pb::attach_request::Kind::Lead(_)) => {
                        let _ = leads.send(led_handle.clone());
                    }
                    _ => {}
                }
            }
        });
        Ok(Response::new(Shown {
            said: Box::pin(futures::stream::iter(said).chain(futures::stream::pending())),
            handle,
            let_go: self.state.let_go.0.clone(),
        }))
    }

    async fn list_terminals(
        &self,
        _: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        let terminals = (self.state.terminals.lock().iter())
            .map(|record| {
                TerminalSummary {
                    record: record.clone(),
                    preview: String::new(),
                }
                .into()
            })
            .collect();
        Ok(Response::new(pb::ListTerminalsResponse { terminals }))
    }

    async fn get_terminal(
        &self,
        request: Request<pb::GetTerminalRequest>,
    ) -> Answer<pb::GetTerminalResponse> {
        let terminal = TerminalSummary {
            record: self.kept(&Handle(request.into_inner().handle))?,
            preview: String::new(),
        };
        Ok(Response::new(pb::GetTerminalResponse {
            terminal: Some(terminal.into()),
            closed_ms: None,
        }))
    }

    async fn open(&self, request: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        let request = OpenRequest::try_from(request.into_inner())?;
        let terminal = self.opened(request).await;
        Ok(Response::new(pb::OpenResponse {
            terminal: Some(terminal.into()),
        }))
    }

    async fn respawn(&self, request: Request<pb::RespawnRequest>) -> Answer<pb::RespawnResponse> {
        let terminal = self.kept(&Handle(request.into_inner().handle))?;
        Ok(Response::new(pb::RespawnResponse {
            terminal: Some(terminal.into()),
        }))
    }

    async fn pin(&self, _: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        Err(unsupported("keeps no pins"))
    }

    async fn wait(&self, _: Request<pb::WaitRequest>) -> Answer<pb::WaitResponse> {
        Err(unsupported("waits on nothing"))
    }

    async fn close(&self, request: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        let handle = Handle(request.into_inner().handle);
        (self.state.terminals.lock()).retain(|record| record.handle != handle);
        Ok(Response::new(pb::CloseResponse {}))
    }

    async fn claim(&self, _: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        Err(unsupported("keeps no control"))
    }

    async fn release(&self, _: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        Err(unsupported("keeps no control"))
    }

    async fn send(&self, _: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        Err(unsupported("takes no input"))
    }

    async fn read_screen(
        &self,
        _: Request<pb::ReadScreenRequest>,
    ) -> Answer<pb::ReadScreenResponse> {
        Err(unsupported("keeps no screen"))
    }

    async fn read_stream(
        &self,
        _: Request<pb::ReadStreamRequest>,
    ) -> Answer<pb::ReadStreamResponse> {
        Err(unsupported("keeps no stream to read"))
    }

    async fn set_theme(&self, _: Request<pb::SetThemeRequest>) -> Answer<pb::SetThemeResponse> {
        Ok(Response::new(pb::SetThemeResponse {}))
    }

    async fn read_log(&self, _: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        Err(unsupported("keeps no logs"))
    }

    async fn shutdown(&self, _: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        Err(unsupported("isn't stopped by a client"))
    }
}
