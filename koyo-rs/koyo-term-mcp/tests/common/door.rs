//! A stand-in for a container's door, as the server's gateway keeps it (`koyo-gateway`'s
//! `doors`): HTTP/2 on its socket, each call passed on by its package, the terminals' to a
//! stand-in terminal daemon and the app's, which must name their chat in `koyo-chat`, to the
//! app's stand-in on its control socket, or answered as the gateway answers with no window
//! acting for the chat. It tells the test each call it passed on, and can end the connections
//! that carried the app's calls, as the gateway's do when its connection to the Mac ends.
//! Nothing here is the gateway's own code.

use std::convert::Infallible;
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use futures::StreamExt as _;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use koyo_daemon::DaemonDir;
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_server::{TerminalService, TerminalServiceServer};
use koyo_rpc::{CHAT_HEADER, Origin};
use koyo_term_control::{Actor, Welcome};
use parking_lot::Mutex;
use tonic::body::Body;
use tonic::codegen::BoxStream;
use tonic::service::Routes;
use tonic::{Code, Request, Response, Status, Streaming};

use super::HEARING;

/// What the door does with a call of the app's.
#[derive(Clone)]
pub enum Window {
    /// Passes it on to the app whose control folder this is, as the gateway passes it to the
    /// Mac whose window acts for the chat.
    Acting(DaemonDir),
    /// Answers it as the gateway does with no window acting for the chat, in these words.
    None(String),
}

/// A call the door passed on: its path, and the chat it named.
#[derive(Clone, Debug, PartialEq)]
pub struct Passed {
    pub path: String,
    pub chat: Option<String>,
}

/// A door listening on its socket until dropped.
pub struct StandInDoor {
    path: PathBuf,
    passed: Receiver<Passed>,
    windows: Arc<Mutex<Vec<UnixStream>>>,
}

/// Where a door's calls go, and what it tells the test.
#[derive(Clone)]
struct Way {
    window: Window,
    terminals: PathBuf,
    tell: Sender<Passed>,
    /// The connection the calls came on, kept to be ended once it carries one of the app's.
    stream: Arc<UnixStream>,
    windows: Arc<Mutex<Vec<UnixStream>>>,
}

impl StandInDoor {
    /// Listens at `path`, passing the app's calls on as `window` says and the terminals' to the
    /// daemon at `terminals`.
    ///
    /// # Panics
    /// When the socket can't be bound.
    pub fn start(path: &Path, window: Window, terminals: &Path) -> StandInDoor {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, passed) = crossbeam_channel::unbounded();
        let windows: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
        let (joined, terminals) = (Arc::clone(&windows), terminals.to_owned());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let way = Way {
                    window: window.clone(),
                    terminals: terminals.clone(),
                    tell: tell.clone(),
                    stream: Arc::new(stream.try_clone().unwrap()),
                    windows: Arc::clone(&joined),
                };
                koyo_rpc::runtime().unwrap().spawn(serve(stream, way));
            }
        });
        StandInDoor {
            path: path.to_owned(),
            passed,
            windows,
        }
    }

    /// Where it listens.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The next call it passed on.
    ///
    /// # Panics
    /// When none is passed on within [`HEARING`].
    pub fn next(&self) -> Passed {
        self.passed.recv_timeout(HEARING).unwrap()
    }

    /// The next call it passed on whose path starts with `start`, those before it let go.
    ///
    /// # Panics
    /// When none is passed on within [`HEARING`].
    pub fn next_at(&self, start: &str) -> Passed {
        loop {
            let passed = self.next();
            if passed.path.starts_with(start) {
                return passed;
            }
        }
    }

    /// Whether no call was passed on that the test hasn't read.
    pub fn asked_nothing(&self) -> bool {
        self.passed.is_empty()
    }

    /// Ends every connection that carried a call of the app's.
    pub fn end_windows(&self) {
        for stream in self.windows.lock().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for StandInDoor {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Serves `stream`, a connection the door took, as HTTP/2 until it ends.
async fn serve(stream: UnixStream, way: Way) {
    stream.set_nonblocking(true).unwrap();
    let stream = tokio::net::UnixStream::from_std(stream).unwrap();
    let service = service_fn(move |request| way.clone().pass(request));
    let builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
    let _ = builder.serve_connection(TokioIo::new(stream), service).await;
}

impl Way {
    /// Passes `request` on by its package, and answers what comes back.
    async fn pass(self, request: hyper::Request<Incoming>) -> Result<hyper::Response<Body>, Infallible> {
        let path = request.uri().path().to_owned();
        let chat = (request.headers().get(CHAT_HEADER))
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let _ = self.tell.send(Passed {
            path: path.clone(),
            chat: chat.clone(),
        });
        if path.starts_with("/koyo.term.v1.") {
            return Ok(forward(&self.terminals, request).await);
        }
        self.windows.lock().push(self.stream.try_clone().unwrap());
        match (&self.window, chat) {
            (_, None) => Ok(Status::invalid_argument("no chat named").into_http()),
            (Window::Acting(folder), Some(_)) => Ok(forward(&folder.socket(), request).await),
            (Window::None(words), Some(_)) => Ok(no_window(words).into_http()),
        }
    }
}

/// The gateway's answer with no window acting for the chat: the app isn't there.
fn no_window(words: &str) -> Status {
    let failure = koyo_proto::pool::v1::Failure {
        code: koyo_proto::pool::v1::ErrorCode::ServiceDown.into(),
        retryable: true,
        details: Some(koyo_proto::pool::v1::failure::Details::Package("koyo.app.v1".into())),
    };
    koyo_rpc::detail::status(Code::Unavailable, words, &failure)
}

/// `request`'s answer from the server on the socket at `socket`, over a connection of its own.
async fn forward(socket: &Path, request: hyper::Request<Incoming>) -> hyper::Response<Body> {
    let stream = koyo_daemon::connect(socket).unwrap();
    stream.set_nonblocking(true).unwrap();
    let stream = tokio::net::UnixStream::from_std(stream).unwrap();
    let (mut sending, connection) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
        .handshake::<_, Incoming>(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    match sending.send_request(request).await {
        Ok(response) => response.map(Body::new),
        Err(error) => Status::unavailable(error.to_string()).into_http(),
    }
}

/// A stand-in terminal daemon: the generated service on its own socket. It welcomes every session,
/// tells the test each hello, and answers every list with none and anything else with nothing it
/// has.
pub struct FakeTerminals {
    path: PathBuf,
    hellos: Receiver<koyo_term_control::Hello>,
}

impl FakeTerminals {
    /// Listens at `path`.
    ///
    /// # Panics
    /// When the socket can't be bound, or the runtime that serves it can't start.
    pub fn start(path: &Path) -> FakeTerminals {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, hellos) = crossbeam_channel::unbounded();
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let routes = move |_: &Origin| Routes::new(TerminalServiceServer::new(Stand { tell: tell.clone() }));
        let serving = koyo_rpc::serve::serve(incoming, routes, std::future::pending());
        koyo_rpc::runtime().unwrap().spawn(serving);
        std::thread::spawn(move || accepted.hand_every(&listener, &Origin::Here));
        FakeTerminals {
            path: path.to_owned(),
            hellos,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The hello of the next session.
    ///
    /// # Panics
    /// When none comes within [`HEARING`].
    pub fn next_hello(&self) -> koyo_term_control::Hello {
        self.hellos.recv_timeout(HEARING).unwrap()
    }

    /// Whether no session said hello that the test hasn't read.
    pub fn heard_nothing(&self) -> bool {
        self.hellos.is_empty()
    }
}

struct Stand {
    tell: Sender<koyo_term_control::Hello>,
}

type Answer<T> = Result<Response<T>, Status>;

fn nothing<T>() -> Answer<T> {
    Err(Status::not_found("the stand-in daemon has no terminals"))
}

#[tonic::async_trait]
impl TerminalService for Stand {
    type WatchStream = BoxStream<pb::WatchResponse>;
    type AttachStream = BoxStream<pb::AttachResponse>;

    async fn watch(&self, request: Request<pb::WatchRequest>) -> Answer<Self::WatchStream> {
        let hello = koyo_term_control::Hello::try_from(request.into_inner()).unwrap();
        let _ = self.tell.send(hello);
        let first = pb::WatchResponse::from(&Welcome {
            session: "1".into(),
            actor: Actor::system(),
            release: "0".into(),
            daemon_version: 0,
        });
        let stream = futures::stream::once(async { Ok(first) }).chain(futures::stream::pending());
        Ok(Response::new(Box::pin(stream)))
    }

    async fn list_worktrees(
        &self,
        _: Request<pb::ListWorktreesRequest>,
    ) -> Answer<pb::ListWorktreesResponse> {
        Ok(Response::new(pb::ListWorktreesResponse::default()))
    }

    async fn list_terminals(
        &self,
        _: Request<pb::ListTerminalsRequest>,
    ) -> Answer<pb::ListTerminalsResponse> {
        Ok(Response::new(pb::ListTerminalsResponse::default()))
    }

    async fn attach(&self, _: Request<Streaming<pb::AttachRequest>>) -> Answer<Self::AttachStream> {
        nothing()
    }

    async fn open(&self, _: Request<pb::OpenRequest>) -> Answer<pb::OpenResponse> {
        nothing()
    }

    async fn pin(&self, _: Request<pb::PinRequest>) -> Answer<pb::PinResponse> {
        nothing()
    }

    async fn rename(&self, _: Request<pb::RenameRequest>) -> Answer<pb::RenameResponse> {
        nothing()
    }

    async fn signal(&self, _: Request<pb::SignalRequest>) -> Answer<pb::SignalResponse> {
        nothing()
    }

    async fn close(&self, _: Request<pb::CloseRequest>) -> Answer<pb::CloseResponse> {
        nothing()
    }

    async fn claim(&self, _: Request<pb::ClaimRequest>) -> Answer<pb::ClaimResponse> {
        nothing()
    }

    async fn release(&self, _: Request<pb::ReleaseRequest>) -> Answer<pb::ReleaseResponse> {
        nothing()
    }

    async fn renew(&self, _: Request<pb::RenewRequest>) -> Answer<pb::RenewResponse> {
        nothing()
    }

    async fn send(&self, _: Request<pb::SendRequest>) -> Answer<pb::SendResponse> {
        nothing()
    }

    async fn read_screen(
        &self,
        _: Request<pb::ReadScreenRequest>,
    ) -> Answer<pb::ReadScreenResponse> {
        nothing()
    }

    async fn read_stream(
        &self,
        _: Request<pb::ReadStreamRequest>,
    ) -> Answer<pb::ReadStreamResponse> {
        nothing()
    }

    async fn set_theme(&self, _: Request<pb::SetThemeRequest>) -> Answer<pb::SetThemeResponse> {
        nothing()
    }

    async fn read_log(&self, _: Request<pb::ReadLogRequest>) -> Answer<pb::ReadLogResponse> {
        nothing()
    }

    async fn read_screenshot(
        &self,
        _: Request<pb::ReadScreenshotRequest>,
    ) -> Answer<pb::ReadScreenshotResponse> {
        nothing()
    }

    async fn get_diagnostics(
        &self,
        _: Request<pb::GetDiagnosticsRequest>,
    ) -> Answer<pb::GetDiagnosticsResponse> {
        nothing()
    }

    async fn shutdown(&self, _: Request<pb::ShutdownRequest>) -> Answer<pb::ShutdownResponse> {
        nothing()
    }
}
