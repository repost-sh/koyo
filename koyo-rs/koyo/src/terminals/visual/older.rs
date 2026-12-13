//! A stand-in for another build's terminal daemon, on the daemon's socket: it welcomes a session
//! as a daemon of another build, stops when told to, and answers nothing else.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_rpc::Origin;
use koyo_term_control::{Actor, TermDir, Welcome};
use tokio::sync::oneshot;
use tonic::codegen::BoxStream;
use tonic::{Request, Response, Status, Streaming};

use crate::visual::Result;

/// The stand-in, serving until a session asks it to stop.
pub(super) struct Older {
    stopped: Arc<AtomicBool>,
}

impl Older {
    pub(super) fn start(dir: &TermDir) -> Result<Older> {
        let socket = dir.socket();
        let listener = koyo_daemon::bind(&socket)
            .map_err(|error| format!("couldn't stand in for the daemon: {error}"))?;
        let runtime = koyo_rpc::runtime().map_err(|error| error.to_string())?;
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let (stop, stopping) = oneshot::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&stopped);
        let service = Stand {
            stop: std::sync::Mutex::new(Some(stop)),
        };
        runtime.spawn(async move {
            let served = koyo_rpc::serve::server()
                .add_service(TerminalServiceServer::new(service))
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = stopping.await;
                })
                .await;
            if let Err(error) = served {
                log::warn!("the stand-in for an older daemon ended: {error}");
            }
            let _ = std::fs::remove_file(&socket);
            done.store(true, Ordering::Release);
        });
        std::thread::Builder::new()
            .name("older-daemon".into())
            .spawn(move || accepted.hand_every(&listener, &Origin::Here))
            .map_err(|error| error.to_string())?;
        Ok(Older { stopped })
    }

    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

struct Stand {
    stop: std::sync::Mutex<Option<oneshot::Sender<()>>>,
}

type Answer<T> = std::result::Result<Response<T>, Status>;

fn only_stops<T>() -> Answer<T> {
    Err(Status::unimplemented("the stand-in for an older daemon only stops"))
}

#[tonic::async_trait]
impl TerminalService for Stand {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = BoxStream<pb::AttachResponse>;

    async fn watch(&self, _: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let first = pb::WatchResponse::from(&Welcome {
            session: "1".into(),
            actor: Actor::system(),
            release: "0.0.1".into(),
            daemon_version: 0,
        });
        let stream = futures::stream::once(async { Ok(first) }).chain(futures::stream::pending());
        Ok(Response::new(Box::pin(stream)))
    }

    async fn shutdown(&self, _: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        if let Some(stop) = self.stop.lock().ok().and_then(|mut stop| stop.take()) {
            let _ = stop.send(());
        }
        Ok(Response::new(pb::ShutdownResponse {}))
    }

    async fn attach(&self, _: Request<Streaming<pb::AttachRequest>>) -> Answer<Self::AttachStream> {
        only_stops()
    }
    async fn list_worktrees(&self, _: Request<pb::ListWorktreesRequest>) -> Answer<pb::ListWorktreesResponse> {
        only_stops()
    }
    async fn list_terminals(&self, _: Request<pb::ListTerminalsRequest>) -> Answer<pb::ListTerminalsResponse> {
        only_stops()
    }
    async fn open(&self, _: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        only_stops()
    }
    async fn pin(&self, _: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        only_stops()
    }
    async fn rename(&self, _: Request<pb::RenameRequest>) -> Answer<pb::RenameResponse> {
        only_stops()
    }
    async fn signal(&self, _: Request<pb::SignalRequest>) -> Answer<pb::SignalResponse> {
        only_stops()
    }
    async fn close(&self, _: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        only_stops()
    }
    async fn claim(&self, _: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        only_stops()
    }
    async fn release(&self, _: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        only_stops()
    }
    async fn renew(&self, _: Request<pb::RenewRequest>) -> Answer<pb::RenewResponse> {
        only_stops()
    }
    async fn send(&self, _: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        only_stops()
    }
    async fn read_screen(&self, _: Request<pb::ReadScreenRequest>) -> Answer<pb::ReadScreenResponse> {
        only_stops()
    }
    async fn read_stream(&self, _: Request<pb::ReadStreamRequest>) -> Answer<pb::ReadStreamResponse> {
        only_stops()
    }
    async fn set_theme(&self, _: Request<pb::SetThemeRequest>) -> Answer<pb::SetThemeResponse> {
        only_stops()
    }
    async fn read_log(&self, _: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        only_stops()
    }
    async fn read_screenshot(&self, _: Request<pb::ReadScreenshotRequest>) -> Answer<pb::ReadScreenshotResponse> {
        only_stops()
    }
    async fn get_diagnostics(&self, _: Request<pb::GetDiagnosticsRequest>) -> Answer<pb::GetDiagnosticsResponse> {
        only_stops()
    }
}
