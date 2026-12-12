//! A blocking client of the workspace service, made over a connector: however the service is
//! reached, the app's own through its socket (`koyo_workspace_control::OwnWorkspace`), a host's
//! through the gateway, or a host's by a phone over TCP (`koyo_frame::Stream`), the client only
//! connects, and never starts or stops it.
//!
//! One connection at a time, made at the first call and again at the first call after it
//! ended, and calls from many threads at once: a reader thread of the connection's own hands
//! each answer to its caller, and the events of what's followed to every subscriber.
//! When the connection ends, the calls waiting fail with [`ClientError::Closed`], subscribers
//! are told [`Notice::Disconnected`], and what was followed is followed no more.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead, BufReader};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use koyo_frame::Behind;
use koyo_frame::Stream;
use koyo_frame::lines::{FrameError, read_frame, write_frame};
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::cloud::Cloud;
use crate::environment::FollowedEnvironment;
use crate::model::{
    Added, Bases, Created, Facts, Followed, Inspected, Listing, Loss, Prefix, Project, Projects,
    Removed, Start, Worktree, WorktreeId,
};
use crate::protocol::{
    ClientFrame, Failure, Hello, MAX_CLIENT_FRAME, MAX_SERVER_FRAME, Request, ServerFrame, Welcome,
};

mod containers;
mod environment;
mod moves;
mod pool;

/// How long the service may take to answer the hello.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a call may take: creating a worktree may fetch its base first.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a write waits for a service that doesn't read.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the client tells its subscribers besides answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// A project was added to the host's projects, which are followed, or removed: they are
    /// these now, in order.
    Projects(Vec<Project>),
    /// A followed project's worktrees changed.
    Worktrees(Followed),
    /// Cloud on the host, which is followed, changed: it is this now.
    Cloud(Cloud),
    /// A followed worktree's environment changed: it is this now.
    Environment(Box<FollowedEnvironment>),
    /// The connection ended: nothing is followed any more until followed again.
    Disconnected,
}

#[derive(Debug)]
pub enum ClientError {
    /// Nothing connected: the service couldn't be reached.
    Offline(io::Error),
    Io(io::Error),
    /// A frame that doesn't read.
    Frame(String),
    /// The service speaks another protocol, and one side is behind.
    Behind(Behind),
    /// The service did what it could, and says what stopped it.
    Failed(Failure),
    /// The connection ended before the answer came.
    Closed,
    Timeout,
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Offline(error) => write!(f, "the workspace can't be reached: {error}"),
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Frame(detail) => write!(f, "a frame that doesn't read: {detail}"),
            ClientError::Behind(behind) => write!(f, "{behind}"),
            ClientError::Failed(failure) => write!(f, "{failure}"),
            ClientError::Closed => f.write_str("the workspace service closed the connection"),
            ClientError::Timeout => f.write_str("the workspace service didn't answer in time"),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<FrameError> for ClientError {
    fn from(error: FrameError) -> Self {
        match error {
            FrameError::Io(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                ClientError::Timeout
            }
            FrameError::Io(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                ClientError::Closed
            }
            FrameError::Io(error) => ClientError::Io(error),
            FrameError::TooLarge(limit) => ClientError::Frame(format!("longer than {limit} bytes")),
            FrameError::Malformed(detail) => ClientError::Frame(detail),
        }
    }
}

/// Gives a stream to the service through a local socket, however it's reached: what the app
/// hands a client of its own service or of a host's through its gateway (`Client::over`), so
/// whoever hands one over names no socket.
pub type Connector = Box<dyn Fn() -> io::Result<UnixStream> + Send + Sync>;

/// Gives a stream to the service, of whatever kind.
type Connect = Box<dyn Fn() -> io::Result<Box<dyn Stream>> + Send + Sync>;

type Subscribers = Arc<Mutex<Vec<Sender<Notice>>>>;

/// A client of one workspace service. Calls may come from many threads at once.
pub struct Client {
    connect: Connect,
    hello: Hello,
    live: Mutex<Option<Arc<Connection>>>,
    subscribers: Subscribers,
}

impl Client {
    /// A client of the service `connect` reaches, as Koyo's `release`. Nothing connects until
    /// the first call.
    pub fn over<S: Stream>(
        connect: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        release: impl Into<String>,
    ) -> Client {
        Client {
            connect: Box::new(move || {
                let stream: Box<dyn Stream> = Box::new(connect()?);
                Ok(stream)
            }),
            hello: Hello::new(release),
            live: Mutex::new(None),
            subscribers: Arc::default(),
        }
    }

    /// The events of what's followed, and word when the connection ends.
    pub fn subscribe(&self) -> Receiver<Notice> {
        let (tx, rx) = crossbeam_channel::unbounded();
        self.subscribers.lock().push(tx);
        rx
    }

    /// The service's welcome, connecting first if need be.
    pub fn welcome(&self) -> Result<Welcome, ClientError> {
        Ok(self.connection()?.welcome.clone())
    }

    /// Ends the connection now, as when the service went: the calls waiting fail, subscribers
    /// hear it, and the next call connects again.
    pub fn disconnect(&self) {
        if let Some(connection) = self.live.lock().take() {
            connection.close();
        }
    }

    pub fn projects(&self) -> Result<Vec<Project>, ClientError> {
        let projects: Projects = self.call(Request::ListProjects)?;
        Ok(projects.projects)
    }

    /// The host's projects now, and [`Notice::Projects`] each time one is added or removed, by
    /// any client, for as long as this connection lasts.
    pub fn follow_projects(&self) -> Result<Vec<Project>, ClientError> {
        let projects: Projects = self.call(Request::FollowProjects)?;
        Ok(projects.projects)
    }

    /// Adds the repository `path` is in, by its main checkout.
    pub fn add_project(&self, path: &Path) -> Result<Added, ClientError> {
        self.call(Request::AddProject {
            path: path.to_owned(),
        })
    }

    pub fn remove_project(&self, project: &Path) -> Result<(), ClientError> {
        self.call_for_effect(Request::RemoveProject {
            project: project.to_owned(),
        })
    }

    pub fn worktrees(&self, project: &Path) -> Result<Listing, ClientError> {
        self.call(Request::ListWorktrees {
            project: project.to_owned(),
        })
    }

    /// `project`'s worktrees now, and [`Notice::Worktrees`] each time they change, for as long
    /// as this connection lasts.
    pub fn follow(&self, project: &Path) -> Result<Listing, ClientError> {
        self.call(Request::FollowWorktrees {
            project: project.to_owned(),
        })
    }

    pub fn branches(&self, project: &Path, prefix: Prefix) -> Result<Bases, ClientError> {
        self.call(Request::ListBranches {
            project: project.to_owned(),
            prefix,
        })
    }

    /// Makes a worktree called `name` of `project` in the host's worktrees folder.
    pub fn create_worktree(
        &self,
        project: &Path,
        name: &str,
        start: Start,
    ) -> Result<Worktree, ClientError> {
        let created: Created = self.call(Request::CreateWorktree {
            project: project.to_owned(),
            name: name.to_owned(),
            start,
        })?;
        Ok(created.worktree)
    }

    /// What removing the worktree `worktree` of `project` would lose, and what runs in it.
    pub fn inspect_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Inspected, ClientError> {
        self.call(Request::InspectWorktree {
            project: project.to_owned(),
            worktree: worktree.clone(),
        })
    }

    /// Stops what runs in the worktree `worktree` of `project` and removes it, and its branch
    /// when `delete_branch`, as long as that loses no more than `loss`, what
    /// [`Client::inspect_worktree`] said.
    pub fn remove_worktree(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        loss: Loss,
        delete_branch: bool,
    ) -> Result<Removed, ClientError> {
        self.call(Request::RemoveWorktree {
            project: project.to_owned(),
            worktree: worktree.clone(),
            loss,
            delete_branch,
        })
    }

    pub fn facts(&self) -> Result<Facts, ClientError> {
        self.call(Request::HostFacts)
    }

    /// Cloud on the host now, and [`Notice::Cloud`] each time it changes, for as long as this
    /// connection lasts.
    pub fn follow_cloud(&self) -> Result<Cloud, ClientError> {
        self.call(Request::FollowCloud)
    }

    /// Prepares the host for Cloud again from its start: **Try Again**.
    pub fn prepare_cloud(&self) -> Result<(), ClientError> {
        self.call_for_effect(Request::PrepareCloud)
    }

    /// Puts new worktrees in `dir`, or in the host's default with none.
    pub fn set_worktrees_dir(&self, dir: Option<&Path>) -> Result<(), ClientError> {
        self.call_for_effect(Request::SetWorktreesDir {
            dir: dir.map(Path::to_owned),
        })
    }

    fn call<T: DeserializeOwned>(&self, request: Request) -> Result<T, ClientError> {
        let output = self.connection()?.call(request)?;
        serde_json::from_value(output).map_err(|error| ClientError::Frame(error.to_string()))
    }

    fn call_for_effect(&self, request: Request) -> Result<(), ClientError> {
        self.connection()?.call(request).map(drop)
    }

    /// The open connection, made now if there is none.
    fn connection(&self) -> Result<Arc<Connection>, ClientError> {
        let mut live = self.live.lock();
        if let Some(connection) = live.as_ref().filter(|connection| !connection.has_ended()) {
            return Ok(Arc::clone(connection));
        }
        let stream = (self.connect)().map_err(ClientError::Offline)?;
        let connection = Connection::over(stream, &self.hello, Arc::clone(&self.subscribers))?;
        *live = Some(Arc::clone(&connection));
        Ok(connection)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// Says `hello` on `stream` and reads the service's answer through `reader`, the same
/// connection: its welcome, or which side is behind, waiting no longer than [`HELLO_TIMEOUT`].
/// How every connection to the service opens, a client's and a fetch's pipe alike.
///
/// The wait is lifted for a welcome alone, the one answer the connection goes on after: a
/// service that says anything else hangs up, and a Mac refuses to set anything on a socket
/// whose other end is gone, which would stand in the place of what the service said.
pub fn greet(
    mut stream: &mut dyn Stream,
    reader: &mut impl BufRead,
    hello: &Hello,
) -> Result<Welcome, ClientError> {
    let hello = ClientFrame::Hello(hello.clone());
    write_frame(&mut stream, &hello, MAX_CLIENT_FRAME)?;
    stream.set_read_timeout(Some(HELLO_TIMEOUT))?;
    match read_frame(reader, MAX_SERVER_FRAME)? {
        Some(ServerFrame::Welcome(welcome)) => {
            stream.set_read_timeout(None)?;
            Ok(welcome)
        }
        Some(ServerFrame::Behind { behind, .. }) => Err(ClientError::Behind(behind)),
        Some(ServerFrame::Error { error, .. }) => Err(ClientError::Failed(error)),
        None => Err(ClientError::Closed),
        Some(_) => Err(ClientError::Frame("expected a welcome".into())),
    }
}

/// One connection, welcomed.
struct Connection {
    writer: Mutex<Box<dyn Stream>>,
    welcome: Welcome,
    next_id: AtomicU64,
    waiting: Mutex<Waiting>,
}

#[derive(Default)]
struct Waiting {
    /// The calls waiting for their answers, by `id`.
    calls: HashMap<u64, Sender<Result<Value, Failure>>>,
    ended: bool,
}

impl Connection {
    /// Says `hello` over `stream` and, welcomed, starts the reader thread.
    fn over(
        mut stream: Box<dyn Stream>,
        hello: &Hello,
        subscribers: Subscribers,
    ) -> Result<Arc<Connection>, ClientError> {
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let welcome = greet(&mut *stream, &mut reader, hello)?;
        let connection = Arc::new(Connection {
            writer: Mutex::new(stream),
            welcome,
            next_id: AtomicU64::new(1),
            waiting: Mutex::default(),
        });
        let reading = Arc::clone(&connection);
        std::thread::Builder::new()
            .name("workspace-client-read".into())
            .spawn(move || reading.read(reader, &subscribers))?;
        Ok(connection)
    }

    fn has_ended(&self) -> bool {
        self.waiting.lock().ended
    }

    /// Ends the connection; the reader thread then finds it ended.
    fn close(&self) {
        let _ = self.writer.lock().shutdown(Shutdown::Both);
    }

    /// Sends `request` and waits for its answer.
    fn call(&self, request: Request) -> Result<Value, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, answer) = crossbeam_channel::bounded(1);
        {
            let mut waiting = self.waiting.lock();
            if waiting.ended {
                return Err(ClientError::Closed);
            }
            waiting.calls.insert(id, tx);
        }
        let call = ClientFrame::Call { id, request };
        if let Err(error) = write_frame(&mut *self.writer.lock(), &call, MAX_CLIENT_FRAME) {
            self.waiting.lock().calls.remove(&id);
            return Err(error.into());
        }
        match answer.recv_timeout(REQUEST_TIMEOUT) {
            Ok(answer) => answer.map_err(ClientError::Failed),
            Err(RecvTimeoutError::Timeout) => {
                self.waiting.lock().calls.remove(&id);
                Err(ClientError::Timeout)
            }
            Err(RecvTimeoutError::Disconnected) => Err(ClientError::Closed),
        }
    }

    /// Reads frames until the connection ends, then fails the calls still waiting and tells
    /// every subscriber.
    fn read(&self, mut reader: BufReader<Box<dyn Stream>>, subscribers: &Subscribers) {
        let why = loop {
            match read_frame::<_, ServerFrame>(&mut reader, MAX_SERVER_FRAME) {
                Ok(Some(ServerFrame::Result { id, output })) => self.answer(id, Ok(output)),
                Ok(Some(ServerFrame::Error {
                    id: Some(id),
                    error,
                })) => self.answer(id, Err(error)),
                Ok(Some(ServerFrame::Projects(projects))) => {
                    tell(subscribers, &Notice::Projects(projects.projects));
                }
                Ok(Some(ServerFrame::Worktrees(followed))) => {
                    tell(subscribers, &Notice::Worktrees(followed));
                }
                Ok(Some(ServerFrame::Cloud(cloud))) => tell(subscribers, &Notice::Cloud(cloud)),
                Ok(Some(ServerFrame::Environment(followed))) => {
                    tell(subscribers, &Notice::Environment(followed));
                }
                Ok(Some(ServerFrame::Error { id: None, error })) => break error.message,
                Ok(Some(ServerFrame::Welcome(_) | ServerFrame::Behind { .. })) => {
                    break "a second answer to the hello".to_owned();
                }
                Ok(Some(ServerFrame::Fetching { .. } | ServerFrame::Joined)) => {
                    break "a pipe's answer to a connection of calls".to_owned();
                }
                Ok(None) => break "the service hung up".to_owned(),
                Err(error) => break ClientError::from(error).to_string(),
            }
        };
        log::debug!("the workspace connection ended: {why}");
        let mut waiting = self.waiting.lock();
        waiting.ended = true;
        waiting.calls.clear();
        drop(waiting);
        tell(subscribers, &Notice::Disconnected);
    }

    fn answer(&self, id: u64, answer: Result<Value, Failure>) {
        if let Some(caller) = self.waiting.lock().calls.remove(&id) {
            let _ = caller.send(answer);
        }
    }
}

/// Sends `notice` to every subscriber, forgetting those gone.
fn tell(subscribers: &Subscribers, notice: &Notice) {
    subscribers
        .lock()
        .retain(|subscriber| subscriber.send(notice.clone()).is_ok());
}
