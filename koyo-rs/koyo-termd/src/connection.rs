//! A session, as the rest of the daemon addresses it: who it is and what it reaches, which the
//! `Watch` call that opened it and the listener it came on decided; the events it hears, which
//! its `Watch` stream sends; and the views it shows terminals in, each on a stream of its own
//! (`outbound::Lane`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_proto::term::v1 as pb;
use koyo_rpc::Caller;
use koyo_term_control::{Actor, ActorKind, ClientKind, Hello, ProtocolError, Theme, Welcome};
use parking_lot::Mutex;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Status;

use crate::contained::TermReach;
use crate::outbound::{Lane, OnDrop};

/// A session.
pub struct Client {
    pub id: u32,
    /// What it reaches, which the listener its connection came on decided.
    pub reach: TermReach,
    /// Who its calls come from: only a call from the same caller acts in it.
    pub caller: Caller,
    pub actor: Actor,
    pub hello: Hello,
    /// Where its `Watch` says it runs, which `Current` reads; a held client's isn't kept.
    pub cwd: Option<PathBuf>,
    events: Mutex<Option<mpsc::UnboundedSender<Result<pb::WatchResponse, Status>>>>,
    /// The streams it shows terminals on, by their lanes' ids.
    lanes: Mutex<HashMap<u64, Arc<Lane>>>,
    /// The client's theme, once it said one: the terminals it leads or opens tell it their
    /// programs.
    theme: Mutex<Option<Theme>>,
}

/// A session's events, as its `Watch` call sends them: it ends once the session is let go.
pub type Events = OnDrop<UnboundedReceiverStream<Result<pb::WatchResponse, Status>>>;

impl Client {
    /// A session `id` of `caller`, as `hello` says, reaching what `reach` says: it, and its
    /// events, the welcome `welcome` makes of its actor first.
    pub fn new(
        id: u32,
        (caller, reach): (Caller, TermReach),
        hello: Hello,
        welcome: impl FnOnce(&Actor) -> Welcome,
    ) -> (Arc<Client>, Events) {
        let (actor, cwd) = match &reach {
            TermReach::Daemon => (actor_for(&hello, id), hello.cwd.clone()),
            TermReach::Worktree(worktree) => (worktree.actor(&hello.name, id), None),
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(pb::WatchResponse::from(&welcome(&actor))));
        let client = Arc::new(Client {
            id,
            reach,
            caller,
            actor,
            hello,
            cwd,
            events: Mutex::new(Some(tx)),
            lanes: Mutex::default(),
            theme: Mutex::default(),
        });
        (client, OnDrop::new(UnboundedReceiverStream::new(rx)))
    }

    /// Sends an event made for every session that hears it.
    pub fn hear(&self, event: &pb::WatchResponse) {
        if let Some(tx) = self.events.lock().as_ref() {
            let _ = tx.send(Ok(event.clone()));
        }
    }

    /// Lets the session's events go: its `Watch` stream ends once it sent what it held.
    pub fn let_go(&self) {
        self.events.lock().take();
    }

    /// Shows a terminal on `lane` from now on.
    pub fn attach(&self, lane: &Arc<Lane>) {
        self.lanes.lock().insert(lane.id, Arc::clone(lane));
    }

    /// Stops showing a terminal on lane `lane`; whether it showed one there.
    pub fn detach(&self, lane: u64) -> bool {
        self.lanes.lock().remove(&lane).is_some()
    }

    /// Ends every stream it shows a terminal on, once each sent what it holds.
    pub fn end_lanes(&self) {
        let lanes = std::mem::take(&mut *self.lanes.lock());
        for lane in lanes.into_values() {
            lane.end();
        }
    }

    pub fn theme(&self) -> Option<Theme> {
        *self.theme.lock()
    }

    pub fn set_theme(&self, theme: Theme) {
        *self.theme.lock() = Some(theme);
    }

    /// Whether this client runs an engine that answers the terminal's queries itself.
    pub fn answers_queries(&self) -> bool {
        self.hello.answers_queries
    }
}

/// Who a client is: the app's user and a command line are the person; a relay is the agent
/// behind it, named by its client name and this session; a service of Koyo's is Koyo.
fn actor_for(hello: &Hello, id: u32) -> Actor {
    match hello.kind {
        ClientKind::Koyo => Actor::system(),
        ClientKind::App | ClientKind::Cli => Actor {
            kind: ActorKind::Human,
            id: "human".into(),
            label: "you".into(),
        },
        ClientKind::Mobile => Actor {
            kind: ActorKind::Human,
            id: format!("mobile:{id:x}"),
            label: if hello.name.is_empty() || hello.name == "koyo" {
                "phone".into()
            } else {
                hello.name.clone()
            },
        },
        ClientKind::Relay => Actor {
            kind: ActorKind::Agent,
            id: format!("{}:{id:x}", hello.name),
            label: hello.name.clone(),
        },
    }
}

/// Why a call has no answer: the daemon, or the terminal's thread, went before it gave one.
pub fn unanswered() -> ProtocolError {
    ProtocolError::new(
        koyo_term_control::ErrorCode::Internal,
        "the call went unanswered, the daemon or the terminal's thread ending first",
    )
    .retryable()
}
