//! A session with the app as a device keeps one with each Mac it follows: a connection made at
//! the first call, its app session opened on it first, and again at the first call after it
//! ended, whose calls and follows are its [`Client`]'s, each numbered from 1 for the first, so
//! what's heard of the app is known to be of the same app session or not. What was followed on a
//! connection that ended is followed again by whoever followed it, as its
//! [`Following`](super::Following) ends.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use koyo_rpc::channel::Pipe;

use super::Client;
use crate::{CallError, Introduction};

/// Makes a client of the app, connected now: how a session reaches it, each time it does.
type Connect = Box<dyn Fn() -> Result<Client, CallError> + Send + Sync>;

/// A session with the app. Calls may come from many threads at once.
pub struct Session {
    connect: Connect,
    /// The client of the connection now, if one is open; held while one is being opened.
    live: Mutex<Option<Arc<Client>>>,
    /// How many it opened, and up to which of them they're over.
    opened: AtomicU64,
    over: AtomicU64,
}

impl Session {
    /// A session with the app `connect` makes a client of each time it connects. Nothing
    /// connects until the first call.
    pub fn new(connect: impl Fn() -> Result<Client, CallError> + Send + Sync + 'static) -> Session {
        Session {
            connect: Box::new(connect),
            live: Mutex::default(),
            opened: AtomicU64::new(0),
            over: AtomicU64::new(0),
        }
    }

    /// A session with the app at the other end of the pipes `connect` opens, each opened as
    /// `introduction` says. Nothing connects until the first call.
    pub fn over<P: Into<Pipe>>(
        connect: impl Fn() -> io::Result<P> + Send + Sync + 'static,
        introduction: Introduction,
    ) -> Session {
        Session::new(move || {
            let pipe = connect().map_err(|error| CallError::unreached(&error))?;
            Client::open(pipe, introduction.clone())
        })
    }

    /// The client of the connection now, connected now if none is open or the last one ended:
    /// every call and follow of the session is made on it, and blocks.
    ///
    /// # Errors
    /// `app_not_running` when the app couldn't be reached; the app's refusal of the session.
    pub fn client(&self) -> Result<Arc<Client>, CallError> {
        self.numbered().map(|(client, _)| client)
    }

    /// The client of the connection now, as [`client`](Session::client) gives it, and its number:
    /// how many connections the session opened, this one the last.
    ///
    /// # Errors
    /// As [`client`](Session::client)'s.
    pub fn numbered(&self) -> Result<(Arc<Client>, u64), CallError> {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let number = self.opened.load(Ordering::Acquire);
        let open = |client: &&Arc<Client>| !client.is_closed() && !self.is_over(number);
        if let Some(client) = live.as_ref().filter(open) {
            return Ok((Arc::clone(client), number));
        }
        *live = None;
        let client = Arc::new((self.connect)()?);
        *live = Some(Arc::clone(&client));
        self.opened.store(number + 1, Ordering::Release);
        Ok((client, number + 1))
    }

    /// The app started again: each connection opened before is over, whether or not its end was
    /// heard yet, and the next call opens another. It waits for none being opened.
    pub fn restarted(&self) {
        self.over.store(self.opened.load(Ordering::Acquire), Ordering::Release);
    }

    /// Whether the connection numbered `number` was opened before the app last started, as far as
    /// was heard ([`restarted`](Session::restarted)).
    pub fn is_over(&self, number: u64) -> bool {
        number <= self.over.load(Ordering::Acquire)
    }

    /// How many connections the session opened: the number of the one open now, or of the last.
    pub fn opened(&self) -> u64 {
        let _opening = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        self.opened.load(Ordering::Acquire)
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}
