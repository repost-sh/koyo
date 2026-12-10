//! The daemon's connections: each client kept while it's connected, by the id its connection
//! is known by, told what every client hears, and its reading waited on until the daemon's stop
//! ends it.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use koyo_daemon::Woken;
use koyo_term_control::{Event, EventKind, Handle, Message};

use super::Daemon;
use crate::connection::Client;
use crate::session::{Cmd, SessionHandle};

impl Daemon {
    /// The id the next connection is known by.
    pub fn next_client_id(&self) -> u32 {
        self.next_client.fetch_add(1, Ordering::AcqRel)
    }

    /// Waits until `stream`, a connection, has something to read, or the daemon's stop ended
    /// its reading.
    pub fn wait_to_read(&self, stream: &UnixStream) -> io::Result<Woken> {
        self.reading.wait(stream)
    }

    pub fn add_client(&self, client: Arc<Client>) {
        self.clients.lock().insert(client.id, client);
    }

    pub fn remove_client(&self, client: &Arc<Client>) {
        self.clients.lock().remove(&client.id);
        self.left.notify_all();
        let sessions: Vec<Arc<SessionHandle>> =
            self.sessions.lock().live.values().cloned().collect();
        for session in sessions {
            let _ = session.tx.send(Cmd::ClientGone {
                client_id: client.id,
                actor: client.actor.clone(),
            });
        }
        for handle in client.attached() {
            client.detach(&handle);
        }
    }

    pub fn clients(&self) -> Vec<Arc<Client>> {
        self.clients.lock().values().cloned().collect()
    }

    /// Tells every client, the event encoded once for all of them.
    pub fn broadcast(&self, handle: &Handle, kind: &EventKind) {
        let message = Message::Event(Event {
            handle: handle.clone(),
            kind: kind.clone(),
        });
        let mut out = Vec::new();
        if let Err(error) = message.encode(&mut out) {
            log::error!("couldn't encode a {:?}: {error}", message.kind());
            return;
        }
        let out = bytes::Bytes::from(out);
        for client in self.clients() {
            client.outbound.send(out.clone());
        }
    }
}
