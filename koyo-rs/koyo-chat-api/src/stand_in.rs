//! A stand-in for the agent host in tests: `koyo.chat.v1` served on a socket the test bound, with
//! nothing of the host behind it. It welcomes every session, answers every call with what the
//! test's [`Answer`] makes of it, by the call's name in the schema (`MarkThreadRead`,
//! `LaunchCliChat`), its params as JSON as the values of this crate write them, and its result
//! read back the same way. What the answer says happened first is told before the
//! answer ([`Reply::events`]), and what the test tells unasked goes to each follow it's for
//! ([`StandIn::tell`]): a change to the chats as lists show them to every follow of the chats,
//! counted for the session that follows them, and a change to a chat to every client that has it
//! open. A file sent up is asked as `WriteAttachment` with its bytes in base64 (`data`) and the
//! size of each piece they came in (`pieces`), and one read back is answered the same way. Which
//! window acts for a container's chat is asked as `GetActingWindow` with the container and the
//! chat (`{ "container", "chat": { "threadId" } }` or `{ "cliChatId" }`), and answered with the
//! device's key in hex (`{ "device" }`) or a refusal of the test's ([`Reply::failed`]).
//! It remembers what it was asked, in order. Asked to shut down, it answers, then stops as the
//! host does: every connection ends, and it listens no more.

mod served;

use std::collections::HashMap;
use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;

use futures::channel::mpsc::UnboundedSender;
use koyo_proto::chat::v1 as pb;
use koyo_rpc::Origin;
use koyo_rpc::serve::{Accepted, ENDS_WITHIN, Server};
use parking_lot::Mutex;
use serde_json::Value;

use crate::convert::events::{open_thread_event, threads_event};
use crate::events::Event;
use crate::failure::{Code, Failure};
use crate::ids::ThreadId;

/// What the stand-in sends for one call: the changes first, then the result, or why it refuses.
pub struct Reply {
    pub events: Vec<Event>,
    pub result: Result<Value, Failure>,
}

impl Reply {
    pub fn of(result: Value) -> Reply {
        Reply {
            events: Vec::new(),
            result: Ok(result),
        }
    }

    /// The call refused, for the reason `why`: the host failed.
    pub fn refused(why: &str) -> Reply {
        Reply::failed(Failure::new(Code::Internal, why))
    }

    /// The call refused as `failure` says.
    pub fn failed(failure: Failure) -> Reply {
        Reply {
            events: Vec::new(),
            result: Err(failure),
        }
    }
}

/// A call the stand-in was asked: its name in the schema, and its params.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub method: &'static str,
    pub params: Value,
}

/// How the stand-in answers a call. It may wait: it runs where waiting is fine.
pub type Answer = dyn Fn(&Call) -> Reply + Send + Sync;

/// The stand-in, serving until it's dropped or asked to shut down.
pub struct StandIn {
    shared: Arc<Shared>,
}

/// Where a session, a follow of the chats or an open chat is told what it's told after its
/// first answer; it ends when this is let go.
type Told<M> = UnboundedSender<Result<M, tonic::Status>>;

/// What its services share with the test.
struct Shared {
    answer: Box<Answer>,
    asked: Mutex<Vec<Call>>,
    /// The number the next session is known by.
    next_session: AtomicU64,
    /// Each session open.
    sessions: Mutex<Vec<Told<pb::OpenSessionResponse>>>,
    /// How many changes the follows of each session's were told, by its id.
    told: Mutex<HashMap<String, u64>>,
    /// Each follow of the chats, and the session it's of, if it names one.
    following: Mutex<Vec<(Option<String>, Told<pb::FollowThreadsResponse>)>>,
    /// Each chat open, by its id.
    opened: Mutex<Vec<(ThreadId, Told<pb::OpenThreadResponse>)>>,
    /// What serves and listens, until it stops.
    running: Mutex<Option<Running>>,
}

/// The server, and the thread that hands it what the socket takes.
struct Running {
    server: Server<Origin>,
    socket: PathBuf,
    stopping: Arc<AtomicBool>,
    accepting: JoinHandle<()>,
}

impl StandIn {
    /// Serves every connection `listener` takes, answering as `answer` says.
    ///
    /// # Errors
    /// When the server can't start, or the listener's thread.
    pub fn serve(
        listener: UnixListener,
        answer: impl Fn(&Call) -> Reply + Send + Sync + 'static,
    ) -> io::Result<StandIn> {
        let socket = (listener.local_addr()?.as_pathname())
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::other("the stand-in's socket has no path"))?;
        let shared = Arc::new(Shared {
            answer: Box::new(answer),
            asked: Mutex::default(),
            next_session: AtomicU64::new(1),
            sessions: Mutex::default(),
            told: Mutex::default(),
            following: Mutex::default(),
            opened: Mutex::default(),
            running: Mutex::new(None),
        });
        let services = Arc::downgrade(&shared);
        let server = Server::start(move |_: &Origin| served::routes(&services))?;
        let stopping = Arc::new(AtomicBool::new(false));
        let (accepted, stop) = (server.accepted().clone(), Arc::clone(&stopping));
        let accepting = std::thread::Builder::new()
            .name("chat-stand-in".into())
            .spawn(move || accept(&listener, &accepted, &stop))?;
        *shared.running.lock() = Some(Running {
            server,
            socket,
            stopping,
            accepting,
        });
        Ok(StandIn { shared })
    }

    /// Tells `event` unasked, as the host tells what changed: a change to the chats as lists show
    /// them to every follow of them, a change to a chat to every client that has it open.
    pub fn tell(&self, event: Event) {
        self.shared.tell(event);
    }

    /// The name of every call, in order.
    pub fn methods(&self) -> Vec<String> {
        (self.shared.asked.lock().iter())
            .map(|call| call.method.to_owned())
            .collect()
    }

    /// The params of every call of `method`, in order.
    pub fn of(&self, method: &str) -> Vec<Value> {
        (self.shared.asked.lock().iter())
            .filter(|call| call.method == method)
            .map(|call| call.params.clone())
            .collect()
    }

    /// Stops as the host does when it goes: every connection ends, and it listens no more.
    pub fn stop(&self) {
        self.shared.stop();
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

/// Hands the server each connection `listener` takes, until `stopping`.
fn accept(listener: &UnixListener, accepted: &Accepted<Origin>, stopping: &AtomicBool) {
    for stream in listener.incoming() {
        if stopping.load(Ordering::Acquire) {
            return;
        }
        let handed = stream.and_then(|stream| accepted.hand(stream, Origin::Here));
        if let Err(error) = handed {
            log::debug!("the chat stand-in takes no more connections: {error}");
            return;
        }
    }
}

impl Shared {
    /// Stops as the host does: its sessions and follows end, then its connections, and only then
    /// does it stop listening and let go of its socket, so nothing reaches it once nothing listens.
    /// Waits for it all, so it's done where waiting is fine.
    fn stop(&self) {
        let Some(running) = self.running.lock().take() else {
            return;
        };
        self.sessions.lock().clear();
        self.following.lock().clear();
        self.opened.lock().clear();
        running.server.stop_within(ENDS_WITHIN);
        running.stopping.store(true, Ordering::Release);
        let _ = UnixStream::connect(&running.socket);
        let _ = running.accepting.join();
        let _ = std::fs::remove_file(&running.socket);
    }

    fn tell(&self, event: Event) {
        let thread = match &event {
            Event::ThreadChanged(changed) => Some(changed.thread_id.clone()),
            Event::ThreadBeside(beside) => Some(beside.thread_id.clone()),
            Event::ItemAppended(appended) => Some(appended.thread_id.clone()),
            _ => None,
        };
        if let Some(thread) = thread {
            if let Some(told) = open_thread_event(event) {
                (self.opened.lock()).retain(|(open, sender)| {
                    *open != thread || sender.unbounded_send(Ok(told.clone())).is_ok()
                });
            }
            return;
        }
        let Some(told) = threads_event(event) else {
            return;
        };
        let message = pb::FollowThreadsResponse {
            kind: Some(pb::follow_threads_response::Kind::Event(told)),
        };
        let mut counts = self.told.lock();
        (self.following.lock()).retain(|(session, sender)| {
            let kept = sender.unbounded_send(Ok(message.clone())).is_ok();
            if let (true, Some(session)) = (kept, session) {
                *counts.entry(session.clone()).or_default() += 1;
            }
            kept
        });
    }
}
