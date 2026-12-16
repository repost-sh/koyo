//! The app's own terminals: its client of the daemon in its data folder, and that daemon, which
//! only this type stops, for good as the app quits with its terminals ended, or for this
//! build's to start in place of another's.

use std::sync::Arc;

use koyo_term_control::{ClientError, Connection, OwnDaemon};
use koyo_term_session::TermClient;

/// The client of the app's own daemon, and the daemon. Clones share both.
#[derive(Clone)]
pub struct OwnTerminals {
    pub client: Arc<TermClient>,
    daemon: OwnDaemon,
}

impl OwnTerminals {
    /// The app's client of its own `daemon`, which it starts when none runs, as Koyo's
    /// `release`. Nothing connects until the first request.
    pub fn new(daemon: OwnDaemon, release: &str) -> OwnTerminals {
        let connecting = daemon.clone();
        let client = TermClient::own(Box::new(move |hello| connecting.connection(hello)), release);
        OwnTerminals { client, daemon }
    }

    pub fn daemon(&self) -> &OwnDaemon {
        &self.daemon
    }

    /// The session with the daemon, as the client's `connection_now` opens it, but `None`
    /// rather than starting the daemon when it isn't running: with no daemon there are no
    /// terminals to ask about.
    pub fn connection_if_running(&self) -> Result<Option<Arc<Connection>>, ClientError> {
        if !self.is_running() {
            return Ok(None);
        }
        self.client.connection_now().map(Some)
    }

    /// Stops the daemon if it runs, and every terminal in it. It's started no more: the views
    /// that lose it stay as they are rather than start it again.
    pub fn shutdown(&self) -> Result<(), ClientError> {
        if !self.is_running() {
            self.daemon.start_no_more();
            return Ok(());
        }
        let connection = self.client.connection_now()?;
        self.daemon.start_no_more();
        connection.shutdown()
    }

    /// Stops a daemon of another build, so the next request starts this build's in its place,
    /// which takes each program back from its holder. A daemon from before holders ends its
    /// programs, the registry keeping its terminals. A daemon of this build is left as it is.
    /// Blocks like a call.
    pub fn replace_daemon(&self) -> Result<(), ClientError> {
        match self.client.welcome() {
            Err(ClientError::OtherBuild(_)) => {}
            other => return other.map(drop),
        }
        OwnDaemon::stop(self.daemon.dir())
    }

    fn is_running(&self) -> bool {
        self.client.connection().is_some() || self.daemon.is_running()
    }
}

#[cfg(test)]
mod tests;
