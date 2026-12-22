//! The daemon's sessions: each kept while its `Watch` stream lasts, by its id, and told what it
//! hears of the terminals it reaches.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use koyo_proto::term::v1 as pb;
use koyo_term_control::{Event, EventKind, TerminalRecord};

use super::Daemon;
use crate::connection::Client;
use crate::resolve;
use crate::session::{Cmd, SessionHandle};

impl Daemon {
    /// The id the next session is known by.
    pub fn next_client_id(&self) -> u32 {
        self.next_client.fetch_add(1, Ordering::AcqRel)
    }

    /// The id the next terminal's stream is known by.
    pub fn next_lane_id(&self) -> u64 {
        self.next_lane.fetch_add(1, Ordering::AcqRel)
    }

    /// The version the next event takes: one past every event said before, so a client that has
    /// a terminal's record as of a version applies only the events after it.
    pub fn next_version(&self) -> u64 {
        self.version.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// The session `id`, while it lasts.
    pub fn client(&self, id: u32) -> Option<Arc<Client>> {
        self.clients.lock().get(&id).cloned()
    }

    pub fn add_client(&self, client: Arc<Client>) {
        self.clients.lock().insert(client.id, client);
    }

    pub fn remove_client(&self, client: &Arc<Client>) {
        self.clients.lock().remove(&client.id);
        let sessions: Vec<Arc<SessionHandle>> =
            self.sessions.lock().live.values().cloned().collect();
        for session in sessions {
            let _ = session.tx.send(Cmd::ClientGone {
                client_id: client.id,
                actor: client.actor.clone(),
            });
        }
        client.end_lanes();
        client.let_go();
    }

    pub fn clients(&self) -> Vec<Arc<Client>> {
        self.clients.lock().values().cloned().collect()
    }

    /// Tells every client that sees `terminal` what happened to it, as of the version its
    /// record took for it, the event made once for all of them: a client of the daemon's socket
    /// hears of every terminal, a held client of those of its worktree's it sees
    /// (`resolve::sees`).
    pub fn broadcast(&self, terminal: &TerminalRecord, kind: &EventKind) {
        let event = pb::WatchResponse::from(&Event {
            handle: terminal.handle.clone(),
            version: terminal.version,
            kind: kind.clone(),
        });
        for client in self.clients() {
            if resolve::sees(&client, terminal) {
                client.hear(&event);
            }
        }
    }
}
