//! A host's services as the phone reaches them (`docs/remote.md` 5.3, 11): for each host it
//! asks something of, the workspace service's client, the agent host's, the terminal daemon's
//! and a session with its app, a Mac's, made on first use over service connections the phone
//! opens itself, and how each service stands from here. A service of another protocol stands
//! behind while the host's other services work (5.5); a host whose gateway offers no app, a
//! server, or whose app doesn't run, has its app offline.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io;
use std::net::TcpStream;
use std::sync::{Arc, Weak};

use futures::executor::block_on_stream;
use koyo_agent_wire::agent_client::AgentClient;
use koyo_agent_wire::client::{self as agent, Client as AgentConnection};
use koyo_agent_wire::protocol::methods::{ClientKind, HelloParams};
use koyo_app_api::rpc::{Client as AppClient, Session as AppSession};
use koyo_app_api::{CallError, ClientInfo, Introduction};
use koyo_frame::{Behind, Side};
use koyo_pool_api::{DeviceId, Intent, Service};
use koyo_term_api as terminals;
use koyo_term_session::TermClient;
use koyo_term_session::client::Notice as TermNotice;
use koyo_workspace_api as workspace;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::calls;
use crate::chats;
use crate::error::PhoneError;
use crate::lists;
use crate::shared::Shared;

/// How a host's service stands from this phone, once something was asked of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    /// It answered the last time it was asked.
    Online,
    /// It couldn't be reached the last time it was asked.
    Offline,
    /// It speaks another protocol: the side behind, and the release it needs.
    Behind(Behind),
}

/// A failure of a client of one of a host's services, as it tells how the service stands.
pub trait Failed: fmt::Display {
    /// The service whose client fails so.
    const SERVICE: Service;

    /// How the service stands after it.
    fn stands(&self) -> ServiceState;
}

impl Failed for workspace::ClientError {
    const SERVICE: Service = Service::Workspace;

    fn stands(&self) -> ServiceState {
        match self {
            workspace::ClientError::Behind(behind) => ServiceState::Behind(behind.clone()),
            workspace::ClientError::Offline(_)
            | workspace::ClientError::Io(_)
            | workspace::ClientError::Closed
            | workspace::ClientError::Timeout
            | workspace::ClientError::OtherBuild(_) => ServiceState::Offline,
            workspace::ClientError::Failed(_) => ServiceState::Online,
        }
    }
}

impl Failed for agent::ClientError {
    const SERVICE: Service = Service::Chats;

    fn stands(&self) -> ServiceState {
        match self {
            agent::ClientError::Mismatch(behind) => ServiceState::Behind(behind.clone()),
            agent::ClientError::Io(_)
            | agent::ClientError::Closed
            | agent::ClientError::Timeout
            | agent::ClientError::OtherBuild => ServiceState::Offline,
            agent::ClientError::Host(_) | agent::ClientError::Json(_) => ServiceState::Online,
        }
    }
}

impl Failed for terminals::ClientError {
    const SERVICE: Service = Service::Terminals;

    fn stands(&self) -> ServiceState {
        match self {
            terminals::ClientError::Behind(behind) => ServiceState::Behind(behind.clone()),
            terminals::ClientError::Io(_)
            | terminals::ClientError::Offline(_)
            | terminals::ClientError::Closed
            | terminals::ClientError::Timeout
            | terminals::ClientError::OtherBuild(_) => ServiceState::Offline,
            terminals::ClientError::Protocol(_) => ServiceState::Online,
        }
    }
}

/// One host's clients.
pub struct Services {
    pub workspace: workspace::Session,
    pub chats: Arc<AgentClient>,
    pub terminals: Arc<TermClient>,
    /// Its app, a Mac's: the person on this phone, as the Mac's gateway names it.
    pub app: AppSession,
}

/// The hosts' clients made so far, and how their services stand.
#[derive(Default)]
pub struct Hosts {
    made: Mutex<HashMap<DeviceId, Arc<Services>>>,
    stand: Mutex<HashMap<DeviceId, BTreeMap<Service, ServiceState>>>,
}

impl Hosts {
    /// How `host`'s services stand, those asked something of.
    pub fn stand(&self, host: &DeviceId) -> BTreeMap<Service, ServiceState> {
        self.stand.lock().get(host).cloned().unwrap_or_default()
    }

    /// The hosts reached so far.
    pub fn all(&self) -> Vec<DeviceId> {
        self.made.lock().keys().copied().collect()
    }

    /// Forgets `host`'s clients and how its services stood: it was removed.
    pub fn forget(&self, host: &DeviceId) {
        self.made.lock().remove(host);
        self.stand.lock().remove(host);
    }
}

impl Shared {
    /// `host`'s clients, made now if none were.
    pub fn services(self: &Arc<Self>, host: DeviceId) -> Result<Arc<Services>, PhoneError> {
        self.address_of(host)?;
        if let Some(made) = self.reached.made.lock().get(&host) {
            return Ok(Arc::clone(made));
        }
        let weak = Arc::downgrade(self);
        let release = self.config.build.release.to_string();
        let reaching = weak.clone();
        let workspace = workspace::Session::over(
            move || connect(&reaching, host, Service::Workspace),
            release.clone(),
        );
        let reaching = weak.clone();
        let hello = HelloParams::new(ClientKind::Mobile, release);
        let chats = AgentClient::over(move || {
            let stream =
                connect(&reaching, host, Service::Chats).map_err(agent::ClientError::Io)?;
            AgentConnection::over(stream, &hello)?.agreed()
        })
        .map_err(|error| PhoneError::Failed(error.to_string()))?;
        let reaching = weak.clone();
        let terminals = TermClient::over_as(
            terminals::ClientKind::Mobile,
            move || connect(&reaching, host, Service::Terminals),
            &self.config.build.release.to_string(),
        );
        let reaching = weak.clone();
        let introduction = Introduction::new(ClientInfo {
            name: self.config.name.to_string(),
            version: self.config.build.release.to_string(),
        });
        let app = AppSession::over(
            move || connect(&reaching, host, Service::App),
            introduction,
        );
        let services = Arc::new(Services {
            workspace,
            chats,
            terminals,
            app,
        });
        let mut made = self.reached.made.lock();
        let kept = Arc::clone(made.entry(host).or_insert(services));
        drop(made);
        chats::follow(&weak, host, &kept)?;
        follow_workspace(&weak, host, &kept)?;
        follow_terminals(&weak, host, &kept)?;
        Ok(kept)
    }

    /// The client of `host`'s workspace service on the connection now, connected now if none is
    /// open, as how the service stands is noted.
    pub fn workspace(self: &Arc<Self>, host: DeviceId) -> Result<workspace::Client, PhoneError> {
        let services = self.services(host)?;
        self.answer(host, services.workspace.client())
    }

    /// The client of `host`'s app on the connection now, connected and its session opened now if
    /// none is open, as how the app stands is noted.
    pub fn app(self: &Arc<Self>, host: DeviceId) -> Result<Arc<AppClient>, PhoneError> {
        let services = self.services(host)?;
        self.on_app(host, services.app.client())
    }

    /// Notes what a call to `host`'s app found of it, and gives its answer: the app's refusal as
    /// it said it; the app out of reach, or of another build, as the service's failure.
    pub fn on_app<T>(&self, host: DeviceId, answer: Result<T, CallError>) -> Result<T, PhoneError> {
        let state = match &answer {
            Ok(_) | Err(CallError::Refused(_)) => ServiceState::Online,
            Err(CallError::AppNotRunning { .. }) => ServiceState::Offline,
            Err(CallError::OtherBuild) => ServiceState::Behind(Behind {
                side: Side::Host,
                needs: self.config.build.release.to_string(),
            }),
        };
        self.stands(host, Service::App, state);
        answer.map_err(|error| match error {
            CallError::Refused(refused) => PhoneError::App(refused),
            CallError::AppNotRunning { .. } | CallError::OtherBuild => PhoneError::Service {
                service: Service::App,
                detail: error.message().to_owned(),
            },
        })
    }

    /// What asking `host`'s `service` found of it.
    pub fn stands(&self, host: DeviceId, service: Service, state: ServiceState) {
        let changed = self
            .reached
            .stand
            .lock()
            .entry(host)
            .or_default()
            .insert(service, state.clone())
            != Some(state);
        if changed {
            self.feed.changed();
        }
    }

    /// Notes what a call to `host`'s service found of it, and gives its answer.
    pub fn answer<T, E: Failed>(
        &self,
        host: DeviceId,
        answer: Result<T, E>,
    ) -> Result<T, PhoneError> {
        let state = answer
            .as_ref()
            .err()
            .map_or(ServiceState::Online, E::stands);
        self.stands(host, E::SERVICE, state);
        answer.map_err(|error| PhoneError::Service {
            service: E::SERVICE,
            detail: error.to_string(),
        })
    }
}

/// Takes each change to what `host`'s workspace client follows, its projects and their
/// worktrees, into the pool's list, on a thread of its own, for as long as the phone lives; when
/// its connection ends, all of it is followed again.
fn follow_workspace(
    shared: &Weak<Shared>,
    host: DeviceId,
    services: &Services,
) -> Result<(), PhoneError> {
    let notices = services.workspace.subscribe();
    let following = shared.clone();
    std::thread::Builder::new()
        .name("phone-workspace".into())
        .spawn(move || {
            for notice in notices {
                let Some(shared) = following.upgrade() else {
                    return;
                };
                match notice {
                    workspace::Notice::Projects(projects) => {
                        lists::projects_changed(&shared, host, projects);
                    }
                    workspace::Notice::Worktrees(followed) => {
                        lists::worktrees_changed(&shared, host, followed);
                    }
                    workspace::Notice::Disconnected => lists::relist_projects(&shared, host),
                    workspace::Notice::Cloud(_) | workspace::Notice::Environment(_) => {}
                }
            }
        })
        .map(drop)
        .map_err(|error| PhoneError::Failed(error.to_string()))
}

/// Lists `host`'s terminals again whenever one opens, closes or is renamed there, or its daemon
/// is reached again, on a thread of its own, for as long as the phone lives.
fn follow_terminals(
    shared: &Weak<Shared>,
    host: DeviceId,
    services: &Services,
) -> Result<(), PhoneError> {
    let notices = services.terminals.subscribe();
    let following = shared.clone();
    std::thread::Builder::new()
        .name("phone-terminals".into())
        .spawn(move || {
            for notice in block_on_stream(notices) {
                let Some(shared) = following.upgrade() else {
                    return;
                };
                let relist = match &notice {
                    TermNotice::Event(event) => lists::lists_change(&event.kind),
                    TermNotice::Reachable => true,
                    TermNotice::Disconnected => false,
                };
                if relist {
                    lists::relist_terminals(&shared, host);
                }
            }
        })
        .map(drop)
        .map_err(|error| PhoneError::Failed(error.to_string()))
}

/// A connection to `service` on `host`, admitted, for a client to speak its protocol over.
fn connect(shared: &Weak<Shared>, host: DeviceId, service: Service) -> io::Result<TcpStream> {
    let shared = shared
        .upgrade()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "the phone stopped"))?;
    calls::reach(&shared, host, Intent::Service(service)).map_err(io::Error::other)
}
