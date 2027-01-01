//! A host's agent host, the compiled one on its fake provider, and a client of it, as the window
//! is: a chat made in a worktree, a message said in it, and its threads followed as they change.
//! And a stand-in in front of one, which passes every call on to it and back but holds a
//! hand-over's take-in until the test lets it go on: what a cut during the hand-over is made in.

use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::marker::PhantomData;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Instant;

use crossbeam_channel::Receiver as Heard;
use koyo_agent::client::{Client, ClientError, Following};
use koyo_agent::events::Event;
use koyo_agent::ids::{MessageId, ThreadId};
use koyo_agent::methods::{
    ClientKind, CreateParams, Delivery, OpenParams, SendParams, Sent, StopParams, ThreadSnapshot,
    ThreadsCreate, TurnsSend, TurnsStop,
};
use koyo_agent::model::{Prompt, ThreadSummary};
use koyo_daemon::DaemonDir;
use koyo_rpc::serve::Server;
use tonic::Status;
use tonic::body::Body;
use tonic::codegen::{Service, http};
use tonic::server::NamedService;
use tonic::service::Routes;
use tonic::transport::Channel;

use crate::{Host, PROGRAM, RELEASE, WAIT};

/// The agent host `script/agent-host` builds, which `script/check` runs before the tests.
pub fn program() -> PathBuf {
    let host =
        Path::new(env!("KOYO_CHECKOUT")).join("koyo-js/koyo-agent-host/dist/koyo-agent-host");
    assert!(
        host.is_file(),
        "{} isn't there: run script/agent-host first",
        host.display()
    );
    host
}

impl Host {
    /// Starts the host's agent host on its fake provider, listening where [`Host::agents`]
    /// says.
    pub(crate) fn start_agents(&self) {
        let mut command =
            koyo_agent::client::host_command(&program(), Path::new(PROGRAM), &[], &self.agents);
        command.env("KOYO_AGENT_PROVIDER", "fake");
        self.run(&self.agents, command);
    }

    /// Stops the host's agent host and starts it again, as a host started again starts it.
    pub(crate) fn restart_agents(&self) {
        koyo_daemon::stop(&self.agents, |_| false).unwrap();
        self.start_agents();
    }

    /// A client of the host's agent host, following its threads.
    pub(crate) fn chats(&self) -> Chats {
        let client = self.agents_client();
        let (tell, heard) = crossbeam_channel::unbounded();
        let (_, following) = client
            .follow_threads(move |event| tell.send(event).is_ok())
            .unwrap();
        Chats {
            client,
            heard,
            _following: following,
        }
    }

    /// The folders whose chats a move holds on its agent host, as the host tells a client that
    /// starts following its threads.
    pub(crate) fn held_folders(&self) -> Vec<String> {
        let (followed, _following) = self.agents_client().follow_threads(|_| false).unwrap();
        followed.held
    }

    fn agents_client(&self) -> Client {
        let stream = koyo_daemon::connect(&self.agents.socket()).unwrap();
        Client::on(stream, ClientKind::Test, RELEASE).unwrap()
    }
}

/// A client of an agent host, which follows its threads.
pub(crate) struct Chats {
    client: Client,
    heard: Heard<Event>,
    _following: Following,
}

impl Chats {
    /// The host's threads, as lists show them now.
    pub(crate) fn threads(&self) -> Vec<ThreadSummary> {
        let (followed, _following) = self.client.follow_threads(|_| false).unwrap();
        followed.summaries
    }

    /// The thread `id` as lists show it now, if the host has it.
    pub(crate) fn thread(&self, id: &ThreadId) -> Option<ThreadSummary> {
        self.threads().into_iter().find(|thread| thread.id == *id)
    }

    /// A new chat in the folder `cwd`, on the fake provider.
    pub(crate) fn create(&self, cwd: &Path) -> ThreadId {
        let params = CreateParams {
            cwd: cwd.display().to_string(),
            provider: Some("fake".into()),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            context_window: None,
            brief: None,
            additional_directories: Vec::new(),
            agent: None,
        };
        self.client.call::<ThreadsCreate>(params).unwrap().id
    }

    /// Says `text` in the chat `id`, starting a turn.
    pub(crate) fn say(&self, id: &ThreadId, text: &str) -> Result<Sent, ClientError> {
        let params = SendParams {
            thread_id: id.clone(),
            prompt: Prompt {
                message_id: MessageId::fresh(),
                text: text.to_owned(),
                attachments: Vec::new(),
            },
            delivery: Delivery::Auto,
        };
        self.client.call::<TurnsSend>(params)
    }

    /// Stops the turn of the chat `id`.
    pub(crate) fn stop(&self, id: &ThreadId) {
        let params = StopParams {
            thread_id: id.clone(),
            force: false,
        };
        self.client.call::<TurnsStop>(params).unwrap();
    }

    /// Ends the turn of the chat `id` at once, its process ended, as a stop the person forces
    /// does.
    pub(crate) fn stop_now(&self, id: &ThreadId) {
        let params = StopParams {
            thread_id: id.clone(),
            force: true,
        };
        self.client.call::<TurnsStop>(params).unwrap();
    }

    /// The chat `id` with its rows, as the window opens it.
    pub(crate) fn open(&self, id: &ThreadId) -> ThreadSnapshot {
        let params = OpenParams {
            thread_id: id.clone(),
            since_seq: None,
        };
        self.client.open_thread(&params, |_| false).unwrap().0
    }

    /// Waits until the chat `id` is as `wanted` says, as lists show it, the changes before
    /// skipped. Fails when it isn't within [`WAIT`].
    pub(crate) fn until(&self, id: &ThreadId, wanted: impl Fn(&ThreadSummary) -> bool) {
        if self.thread(id).is_some_and(|thread| wanted(&thread)) {
            return;
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(Event::ThreadSummary(thread)) if thread.id == *id && wanted(&thread) => return,
                Ok(_) => {}
                Err(error) => panic!("the chat never came to it, {error}: {:?}", self.thread(id)),
            }
        }
    }
}

/// A stand-in in front of an agent host, holding the take-in it was told to: it says so on
/// `asked`, and refuses that call, as a cut connection would end it, when it's cut. It passes
/// every other call on all along.
pub(crate) struct Between {
    pub(crate) asked: Receiver<()>,
    held: Sender<()>,
}

impl Between {
    /// A stand-in listening where `at` says, in front of the agent host in `behind`, holding
    /// the `nth` take-in of a hand-over it's asked for: on its socket, which this host's own
    /// processes call, and on its forwarded socket, which the gateway passes another host's calls
    /// on to, each passed on to the agent host's of the same kind.
    pub(crate) fn start(at: &DaemonDir, behind: &DaemonDir, nth: usize) -> Between {
        std::fs::create_dir_all(at.root()).unwrap();
        let (asked, heard) = std::sync::mpsc::channel();
        let (go, waiting) = std::sync::mpsc::channel();
        let hold = Arc::new(Hold {
            nth,
            seen: AtomicUsize::new(0),
            asked: Mutex::new(asked),
            go: Mutex::new(waiting),
        });
        let server =
            Arc::new(Server::start(move |behind: &Channel| passing(behind, &hold)).unwrap());
        for (front, back) in [
            (at.socket(), behind.socket()),
            (at.forwarded(), behind.forwarded()),
        ] {
            let listener = koyo_daemon::bind(&front).unwrap();
            let server = Arc::clone(&server);
            std::thread::spawn(move || pass(&listener, &server, &back));
        }
        Between {
            asked: heard,
            held: go,
        }
    }

    /// Ends the take-in it holds, as a cut between the hosts would.
    pub(crate) fn cut(self) {
        drop(self.held);
    }
}

/// Which take-in the stand-in holds, how many it's seen, and the test's two ends.
struct Hold {
    nth: usize,
    seen: AtomicUsize,
    asked: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
}

/// Hands `server` each connection `listener` takes, with a channel of its own to the agent host
/// at `behind`, which the calls on it are passed on to: for as long as the test runs, as the
/// server is served until it's dropped.
fn pass(listener: &UnixListener, server: &Server<Channel>, behind: &Path) {
    let accepted = server.accepted();
    let runtime = koyo_rpc::runtime().unwrap();
    for stream in listener.incoming() {
        let (Ok(stream), Ok(host)) = (stream, koyo_daemon::connect(behind)) else {
            return;
        };
        let Ok((channel, _ended)) = runtime.block_on(koyo_rpc::channel::on(host)) else {
            return;
        };
        if accepted.hand(stream, channel).is_err() {
            return;
        }
    }
}

/// The agent host's three services, each passing its calls on over `behind`.
fn passing(behind: &Channel, hold: &Arc<Hold>) -> Routes {
    Routes::default()
        .add_service(Passing::<Chat>::over(behind, hold))
        .add_service(Passing::<CliChat>::over(behind, hold))
        .add_service(Passing::<Move>::over(behind, hold))
}

/// The call that takes a piece of a hand-over in.
const TAKE_IN: &str = "/koyo.chat.v1.MoveService/TakeIn";

/// Each of the host's services, which the stand-in serves by its name.
struct Chat;
struct CliChat;
struct Move;

impl NamedService for Passing<Chat> {
    const NAME: &'static str = "koyo.chat.v1.ChatService";
}

impl NamedService for Passing<CliChat> {
    const NAME: &'static str = "koyo.chat.v1.CliChatService";
}

impl NamedService for Passing<Move> {
    const NAME: &'static str = "koyo.chat.v1.MoveService";
}

/// A service of the host's, `S`, passed on as it is.
struct Passing<S> {
    service: PhantomData<S>,
    behind: Channel,
    hold: Arc<Hold>,
}

impl<S> Passing<S> {
    fn over(behind: &Channel, hold: &Arc<Hold>) -> Passing<S> {
        Passing {
            service: PhantomData,
            behind: behind.clone(),
            hold: Arc::clone(hold),
        }
    }
}

impl<S> Clone for Passing<S> {
    fn clone(&self) -> Self {
        Passing::over(&self.behind, &self.hold)
    }
}

impl<S> Service<http::Request<Body>> for Passing<S> {
    type Response = http::Response<Body>;
    type Error = Infallible;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Infallible>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<Body>) -> Self::Future {
        let (mut behind, hold) = (self.behind.clone(), Arc::clone(&self.hold));
        Box::pin(async move {
            if request.uri().path() == TAKE_IN && !hold.lets_through().await {
                return Ok(Status::unavailable("the hosts were cut apart").into_http());
            }
            let answered = async {
                poll_fn(|cx| behind.poll_ready(cx)).await?;
                behind.call(request).await
            };
            Ok(answered
                .await
                .unwrap_or_else(|error| Status::unavailable(error.to_string()).into_http()))
        })
    }
}

impl Hold {
    /// Whether a take-in goes on: the one it holds once the test lets it, which it says it was
    /// asked; not once the test cut it.
    async fn lets_through(self: Arc<Self>) -> bool {
        if self.seen.fetch_add(1, Ordering::SeqCst) + 1 != self.nth {
            return true;
        }
        let _ = self.asked.lock().unwrap().send(());
        tokio::task::spawn_blocking(move || self.go.lock().unwrap().recv().is_ok())
            .await
            .unwrap_or(false)
    }
}
