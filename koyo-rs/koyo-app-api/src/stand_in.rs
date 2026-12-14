//! A stand-in of the app for tests: `koyo.app.v1` served on a control folder's socket, claimed
//! as the app claims it, with nothing of the app behind it. It welcomes every session with the
//! grant it was given, answers every call with what the test's [`Answer`] makes of it (the
//! operation's name, its input and its request id, as JSON), reads each state of a follow the
//! same way, as a call of the read followed, and tells the test what it was asked
//! ([`StandIn::next_within`]). A call naming no session it opened is refused, as the app
//! refuses one. Stopping it ends every connection, as a quitting app does.

mod served;

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_daemon::{DaemonDir, Stopper};
use koyo_rpc::serve::Server;
use parking_lot::Mutex;
use serde_json::Value;

use crate::{ControlError, Introduction, Scope};
use served::Served;

/// How the stand-in answers a call, and reads a follow's state: as the output of the call's
/// operation, or why not. It may wait: it runs where waiting is fine.
pub type Answer = Arc<dyn Fn(&Call) -> Result<Value, ControlError> + Send + Sync>;

/// A call the stand-in was asked, or a read of a follow's state: its operation's name, its
/// input and its request id.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub operation: &'static str,
    pub input: Value,
    pub request_id: Option<String>,
}

/// What the stand-in was asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// A session, by who it says it is.
    Open(Introduction),
    /// A call in a session.
    Call(Call),
    /// A follow, once it's under way, by the read followed.
    Follow(&'static str),
}

/// The stand-in, serving until it's stopped or dropped.
pub struct StandIn {
    shared: Arc<Shared>,
    server: Option<Server<()>>,
    stopper: Stopper,
    accepting: Option<JoinHandle<()>>,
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

/// A follow under way: the read it follows, and what reads and sends its next state, answering
/// whether the follow still takes them.
struct Follow {
    operation: &'static str,
    next: Box<dyn FnMut(&Answer) -> bool + Send>,
}

impl StandIn {
    /// A stand-in serving on `folder`'s socket, which it claims as the app does, welcoming
    /// every session with `grant` and answering with `answer`.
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
        let services = Served(Arc::clone(&shared));
        let server = Server::start(move |(): &()| served::routes(&services))?;
        let claimed = crate::rpc::claim(folder, env!("CARGO_PKG_VERSION"))?;
        let (stopper, stopping) = koyo_daemon::stopper()?;
        let (accepted, kept) = (server.accepted().clone(), Arc::clone(&shared));
        let accepting = std::thread::Builder::new()
            .name("stand-in".into())
            .spawn(move || {
                koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
                    if let Ok(ours) = stream.try_clone() {
                        kept.streams.lock().push(ours);
                    }
                    if let Err(error) = accepted.hand(stream, ()) {
                        log::warn!("the stand-in couldn't serve a connection: {error}");
                    }
                });
            })?;
        Ok(StandIn {
            shared,
            server: Some(server),
            stopper,
            accepting: Some(accepting),
        })
    }

    /// What it's asked next, or nothing when nothing is within `wait`.
    pub fn next_within(&self, wait: Duration) -> Option<Heard> {
        self.shared.heard.recv_timeout(wait).ok()
    }

    /// Has every follow of `Op` read its state again and sent it, as the app does when what it
    /// follows changed.
    pub fn push<Op: crate::rpc::Follow>(&self) {
        let answer = &self.shared.answer;
        (self.shared.follows.lock())
            .retain_mut(|follow| follow.operation != Op::NAME || (follow.next)(answer));
    }

    /// Stops it: it lets its folder go and ends every connection, as a quitting app does.
    pub fn stop(&mut self) {
        let Some(accepting) = self.accepting.take() else {
            return;
        };
        self.stopper.stop();
        if accepting.join().is_err() {
            log::warn!("the stand-in's socket thread panicked");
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
