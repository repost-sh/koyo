//! A session with the app as a device keeps one with each Mac it follows: a connection made at
//! the first call, its app session opened on it first, and again at the first call after it
//! ended, whose calls and follows are its [`Client`]'s. What was followed on a connection that
//! ended is followed again by whoever followed it, as its [`Following`](super::Following) ends.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use koyo_rpc::channel::Pipe;

use super::Client;
use crate::{CallError, Introduction};

/// Makes a client of the app, connected now: how a session reaches it, each time it does.
type Connect = Box<dyn Fn() -> Result<Client, CallError> + Send + Sync>;

/// A session with the app. Calls may come from many threads at once.
pub struct Session {
    connect: Connect,
    live: Mutex<Option<Arc<Client>>>,
}

impl Session {
    /// A session with the app `connect` makes a client of each time it connects. Nothing
    /// connects until the first call.
    pub fn new(connect: impl Fn() -> Result<Client, CallError> + Send + Sync + 'static) -> Session {
        Session {
            connect: Box::new(connect),
            live: Mutex::new(None),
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
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(client) = live.as_ref().filter(|client| !client.is_closed()) {
            return Ok(Arc::clone(client));
        }
        *live = None;
        let client = Arc::new((self.connect)()?);
        *live = Some(Arc::clone(&client));
        Ok(client)
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").finish_non_exhaustive()
    }
}
