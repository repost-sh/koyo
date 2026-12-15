//! A stand-in of the app for tests: `koyo.app.v1` served on a control folder's socket and on its
//! forwarded socket, where the gateway passes the pool's devices' calls, claimed as the app
//! claims it, with nothing of the app behind it. It welcomes every session with the grant it
//! was given, answers every call with what the test's [`Answer`] makes of it (the operation's
//! name, its input, its request id and who called, as the socket it came on and the gateway say),
//! reads each state of a follow the same way, as a call of what's followed (the read's name, or
//! `look`), with the Cloud chat each names, and tells the test what it was asked ([`StandIn::next_within`]). A call naming no
//! session it opened is refused, and one passed on by the gateway that names no caller, as the
//! app refuses them. Stopping it ends every connection, as a quitting app does.

mod served;

use std::io;
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_daemon::{DaemonDir, Stopper, Stopping};
use koyo_rpc::serve::{Accepted, Server};
use koyo_rpc::{Caller, DoorChat, Origin};
use parking_lot::Mutex;
use serde_json::Value;

use crate::{ControlError, Introduction, Scope};

/// How the stand-in answers a call, and reads a follow's state: as the output of the call's
/// operation, or why not. It may wait: it runs where waiting is fine.
pub type Answer = Arc<dyn Fn(&Call) -> Result<Value, ControlError> + Send + Sync>;

/// A call the stand-in was asked, or a read of a follow's state: its operation's name (or
/// `look`), its input, its request id, who made it, and the Cloud chat it names, as a call
/// through a container's door does.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub operation: &'static str,
    pub input: Value,
    pub request_id: Option<String>,
    pub caller: Caller,
    pub chat: Option<DoorChat>,
}

/// What the stand-in was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// A session, by who it says it is.
    Open(Introduction),
    /// A call in a session.
    Call(Call),
    /// A follow, once it's under way, by what's followed: the read's name, or `look`.
    Follow(&'static str),
}

/// The stand-in, serving until it's stopped or dropped.
pub struct StandIn {
    shared: Arc<Shared>,
    server: Option<Server<Origin>>,
    stopper: Stopper,
    accepting: Vec<JoinHandle<()>>,
}

/// What its services share with the test.
struct Shared {
    grant: Vec<Scope>,
    answer: Answer,
    told: Sender<Heard>,
    heard: Receiver<Heard>,
    /// The number the next session is known by.
    next_session: AtomicU64,
    /// The sessions it opened.
    sessions: Mutex<Vec<String>>,
    /// The follows under way.
    follows: Mutex<Vec<Follow>>,
    /// Its end of every connection its socket took, to end them as it stops.
    streams: Mutex<Vec<UnixStream>>,
}

/// A follow under way: what it follows, and what reads and sends its next state, answering
/// whether the follow still takes them.
struct Follow {
    operation: &'static str,
    next: Box<dyn FnMut(&Answer) -> bool + Send>,
}

impl StandIn {
    /// A stand-in serving on `folder`'s socket and its forwarded socket, which it claims as the
    /// app does, welcoming every session with `grant` and answering with `answer`.
    ///
    /// # Errors
    /// When the folder can't be claimed, or the server can't start.
    pub fn start(folder: &DaemonDir, grant: Vec<Scope>, answer: Answer) -> io::Result<StandIn> {
        let (told, heard) = crossbeam_channel::unbounded();
        let shared = Arc::new(Shared {
            grant,
            answer,
            told,
            heard,
            next_session: AtomicU64::new(1),
            sessions: Mutex::default(),
            follows: Mutex::default(),
            streams: Mutex::default(),
        });
        let services = Arc::clone(&shared);
        let server = Server::start(move |origin: &Origin| served::routes(&services, origin))?;
        let claimed = crate::rpc::claim(folder, env!("CARGO_PKG_VERSION"))?;
        let forwarded = claimed.listen_forwarded(folder)?;
        let (stopper, stopping) = koyo_daemon::stopper()?;
        let stopping = Arc::new(stopping);
        let accepted = server.accepted();
        let accepting = vec![
            accept((forwarded, Origin::Forwarded), |held| &held.0, accepted, &shared, &stopping)?,
            accept((claimed, Origin::Here), |held| &held.0.listener, accepted, &shared, &stopping)?,
        ];
        Ok(StandIn {
            shared,
            server: Some(server),
            stopper,
            accepting,
        })
    }

    /// What it's asked next, or nothing when nothing is within `wait`.
    pub fn next_within(&self, wait: Duration) -> Option<Heard> {
        self.shared.heard.recv_timeout(wait).ok()
    }

    /// Has every follow of `F` read its state again and sent it, as the app does when what it
    /// follows changed.
    pub fn push<F: crate::rpc::Follow>(&self) {
        let answer = &self.shared.answer;
        (self.shared.follows.lock())
            .retain_mut(|follow| follow.operation != F::FOLLOWS || (follow.next)(answer));
    }

    /// Stops it: it lets its folder go and ends every connection, as a quitting app does.
    pub fn stop(&mut self) {
        if self.accepting.is_empty() {
            return;
        }
        self.stopper.stop();
        for accepting in self.accepting.drain(..) {
            if accepting.join().is_err() {
                log::warn!("the stand-in's socket thread panicked");
            }
        }
        for stream in self.shared.streams.lock().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.shared.follows.lock().clear();
        self.server = None;
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Hands every connection the listener `held` holds takes, from this user alone, to the server
/// as having come on the listener its origin names, on a thread of its own, until `stopping`
/// says to stop; then what it holds goes: the listener, and with the socket's the folder's claim.
fn accept<K: Send + 'static>(
    held: (K, Origin),
    listener: fn(&(K, Origin)) -> &UnixListener,
    accepted: &Accepted<Origin>,
    shared: &Arc<Shared>,
    stopping: &Arc<Stopping>,
) -> io::Result<JoinHandle<()>> {
    let (accepted, kept, stopping) = (accepted.clone(), Arc::clone(shared), Arc::clone(stopping));
    std::thread::Builder::new()
        .name("stand-in".into())
        .spawn(move || {
            let origin = held.1.clone();
            koyo_daemon::serve(listener(&held), &stopping, |stream| {
                if let Ok(ours) = stream.try_clone() {
                    kept.streams.lock().push(ours);
                }
                if let Err(error) = accepted.hand(stream, origin.clone()) {
                    log::warn!("the stand-in couldn't serve a connection: {error}");
                }
            });
        })
}
