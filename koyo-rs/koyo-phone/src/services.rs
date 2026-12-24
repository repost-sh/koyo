//! A host's services as the phone reaches them (DESIGN 5.1): for each host it asks something of,
//! the workspace service's client, the agent host's, the terminal daemon's and a session with its
//! app, a Mac's, each made on first use on the host's one connection (`host`), which carries them
//! all, and how each service stands from here. A service that lacks a call the phone makes, its
//! host's build behind, stands behind while the host's other services work; a Mac whose app
//! doesn't run has its app offline.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io;
use std::sync::{Arc, Weak};

use futures::executor::block_on_stream;
use koyo_app_api::rpc::{Client as AppClient, Session as AppSession};
use koyo_app_api::{CallError, ClientInfo, Introduction};
use koyo_chat_api::client as agent;
use koyo_chat_api::methods::ClientKind;
use koyo_chat_api::session::Session as ChatSession;
use koyo_pool_api::{Build, DeviceId};
use koyo_term_api as terminals;
use koyo_term_session::TermClient;
use koyo_term_session::client::Notice as TermNotice;
use koyo_workspace_api as workspace;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::home::Part;
use crate::host::{self, Up};
use crate::shared::Shared;
use crate::{chats, follows, lists};

/// A host's service the phone reaches, by the package it calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    /// The terminal daemon, `koyo.term.v1`.
    Terminals,
    /// The agent host, `koyo.chat.v1`.
    Chats,
    /// The workspace service, `koyo.workspace.v1`.
    Workspace,
    /// A Mac's app, `koyo.app.v1`: its layouts, panes and settings.
    App,
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Service::Terminals => "terminals",
            Service::Chats => "chats",
            Service::Workspace => "workspace",
            Service::App => "app",
        })
    }
}

/// How a host's service stands from this phone, once something was asked of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    /// It answered the last time it was asked.
    Online,
    /// It couldn't be reached the last time it was asked.
    Offline,
    /// Its host answered the last time it was asked, and the service isn't running there, as the
    /// host's gateway said.
    Down,
    /// It lacks a call the phone makes: its host runs `build`, as the host's entry says, which
    /// is behind this phone's.
    Behind { build: Build },
}

/// How a service stood after a call to it failed, its host's build aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stood {
    Online,
    Offline,
    /// Its host answered, and it isn't running there.
    Down,
    /// It lacks the call.
    Behind,
}

/// A failure of a client of one of a host's services, as it tells how the service stands.
pub trait Failed: fmt::Display {
    /// The service whose client fails so.
    const SERVICE: Service;

    /// How the service stands after it.
    fn stands(&self) -> Stood;
}

impl Failed for workspace::ClientError {
    const SERVICE: Service = Service::Workspace;

    fn stands(&self) -> Stood {
        match self {
            workspace::ClientError::Behind(_) => Stood::Behind,
            workspace::ClientError::Down(_) => Stood::Down,
            workspace::ClientError::Offline(_)
            | workspace::ClientError::Io(_)
            | workspace::ClientError::Closed
            | workspace::ClientError::Timeout
            | workspace::ClientError::OtherBuild(_) => Stood::Offline,
            workspace::ClientError::Failed(_) => Stood::Online,
        }
    }
}

impl Failed for agent::ClientError {
    const SERVICE: Service = Service::Chats;

    fn stands(&self) -> Stood {
        match self {
            agent::ClientError::Behind(_) => Stood::Behind,
            agent::ClientError::Down(_) => Stood::Down,
            agent::ClientError::Offline(_)
            | agent::ClientError::Io(_)
            | agent::ClientError::Closed
            | agent::ClientError::Timeout
            | agent::ClientError::OtherBuild => Stood::Offline,
            agent::ClientError::Failed(_) => Stood::Online,
        }
    }
}

impl Failed for terminals::ClientError {
    const SERVICE: Service = Service::Terminals;

    fn stands(&self) -> Stood {
        match self {
            terminals::ClientError::Behind(_) => Stood::Behind,
            terminals::ClientError::Down(_) => Stood::Down,
            terminals::ClientError::Io(_)
            | terminals::ClientError::Offline(_)
            | terminals::ClientError::Closed
            | terminals::ClientError::Timeout
            | terminals::ClientError::OtherBuild(_) => Stood::Offline,
            terminals::ClientError::Protocol(_) => Stood::Online,
        }
    }
}

/// One host's clients.
pub struct Services {
    pub workspace: workspace::Session,
    pub chats: Arc<ChatSession>,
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
    /// `host`'s clients, made now if none were, each connecting on the host's one connection.
    pub fn services(self: &Arc<Self>, host: DeviceId) -> Result<Arc<Services>, PhoneError> {
        self.address_of(host)?;
        if let Some(made) = self.reached.made.lock().get(&host) {
            return Ok(Arc::clone(made));
        }
        let weak = Arc::downgrade(self);
        let release = self.config.build.release.to_string();
        let reaching = weak.clone();
        let releasing = release.clone();
        let workspace = workspace::Session::new(move || {
            let up = connect(&reaching, host).map_err(workspace::ClientError::Offline)?;
            Ok(workspace::Client::on_channel(up.channel, up.ended, releasing.clone()))
        });
        let reaching = weak.clone();
        let releasing = release.clone();
        let chats = ChatSession::new(move || {
            let up = connect(&reaching, host).map_err(agent::ClientError::Offline)?;
            agent::Client::on_channel(up.channel, up.ended, ClientKind::Mobile, releasing.clone())
        })
        .map_err(|error| PhoneError::Failed(error.to_string()))?;
        let reaching = weak.clone();
        let terminals = TermClient::on_channels_named(
            terminals::ClientKind::Mobile,
            self.config.name.as_str(),
            move || connect(&reaching, host).map(|up| (up.channel, up.ended)),
            &release,
        );
        let reaching = weak.clone();
        let introduction = Introduction::new(ClientInfo {
            name: self.config.name.to_string(),
            version: release,
        });
        let app = AppSession::new(move || {
            let up = connect(&reaching, host).map_err(|error| CallError::unreached(&error))?;
            let opened = AppClient::open_on(&up.channel, up.ended, introduction.clone())?;
            if let Some(shared) = reaching.upgrade() {
                follows::wake_app(&shared, host);
            }
            Ok(opened)
        });
        let services = Arc::new(Services {
            workspace,
            chats,
            terminals,
            app,
        });
        let mut made = self.reached.made.lock();
        let (kept, inserted) = match made.entry(host) {
            std::collections::hash_map::Entry::Occupied(entry) => (Arc::clone(entry.get()), false),
            std::collections::hash_map::Entry::Vacant(entry) => {
                (Arc::clone(entry.insert(services)), true)
            }
        };
        drop(made);
        if inserted {
            chats::follow(&weak, host, &kept)?;
            follow_workspace(&weak, host, &kept)?;
            follow_terminals(&weak, host, &kept)?;
        }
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
        self.app_numbered(host).map(|(client, _)| client)
    }

    /// The client of `host`'s app, as [`app`](Shared::app) gives it, and the number of its session
    /// with the app, from 1 for the first: a session opened, as the app started again, is a new
    /// one, and has what's followed of `host` followed again on it (`follows`).
    pub fn app_numbered(
        self: &Arc<Self>,
        host: DeviceId,
    ) -> Result<(Arc<AppClient>, u64), PhoneError> {
        let services = self.services(host)?;
        self.on_app(host, services.app.numbered())
    }

    /// The number of the last session the phone opened with `host`'s app; 0 before it opened one.
    /// One being opened, which may dial the host, is waited for, holding no other host's clients.
    pub fn app_opened(&self, host: DeviceId) -> u64 {
        let services = self.reached.made.lock().get(&host).cloned();
        services.map_or(0, |services| services.app.opened())
    }

    /// `host`'s app started again: the sessions opened with it before are over, and what's followed
    /// of it is followed again at once (`follows`).
    pub fn app_started(&self, host: DeviceId) {
        let services = self.reached.made.lock().get(&host).cloned();
        if let Some(services) = services {
            services.app.restarted();
        }
        follows::wake_app(self, host);
    }

    /// Whether the session with `host`'s app numbered `number` is over, the app started since.
    pub fn app_over(&self, host: DeviceId, number: u64) -> bool {
        let services = self.reached.made.lock().get(&host).cloned();
        services.is_none_or(|services| services.app.is_over(number))
    }

    /// Notes what a call to `host`'s app found of it, and gives its answer: the app's refusal as
    /// it said it; the app out of reach, or of another build, as the service's failure.
    pub fn on_app<T>(&self, host: DeviceId, answer: Result<T, CallError>) -> Result<T, PhoneError> {
        let stood = match &answer {
            Ok(_) | Err(CallError::Refused(_)) => Stood::Online,
            Err(CallError::AppNotRunning { .. }) => Stood::Offline,
            Err(CallError::OtherBuild) => Stood::Behind,
        };
        self.stands(host, Service::App, stood);
        answer.map_err(|error| match error {
            CallError::Refused(refused) => PhoneError::App(refused),
            CallError::AppNotRunning { .. } | CallError::OtherBuild => PhoneError::Service {
                service: Service::App,
                detail: error.message().to_owned(),
            },
        })
    }

    /// What asking `host`'s `service` found of it: behind, as of the build its entry says. A host
    /// that is no member any more stands nowhere.
    pub fn stands(&self, host: DeviceId, service: Service, stood: Stood) {
        let state = match stood {
            Stood::Online => ServiceState::Online,
            Stood::Offline => ServiceState::Offline,
            Stood::Down => ServiceState::Down,
            Stood::Behind => match self.build_of(host) {
                Some(build) => ServiceState::Behind { build },
                None => return,
            },
        };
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
        let stood = answer.as_ref().err().map_or(Stood::Online, E::stands);
        self.stands(host, E::SERVICE, stood);
        answer.map_err(|error| PhoneError::Service {
            service: E::SERVICE,
            detail: error.to_string(),
        })
    }
}

/// Takes each change to what `host`'s workspace client follows, its projects and their
/// worktrees, into the pool's list, on a thread of its own, for as long as the phone lives; when
/// its connection ends, all of it is asked for again.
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
                    workspace::Notice::Disconnected => {
                        follows::wake_part(&shared, host, Part::Projects);
                    }
                    workspace::Notice::Cloud(_) | workspace::Notice::Environment(_) => {}
                }
            }
        })
        .map(drop)
        .map_err(|error| PhoneError::Failed(error.to_string()))
}

/// Takes in what `host`'s terminal daemon says of its terminals, and lists them again, and attaches
/// again those attached, once it's reached again, on a thread of its own, for as long as the phone
/// lives.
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
                match &notice {
                    TermNotice::Event(event) => lists::terminals::heard(&shared, host, event),
                    TermNotice::Reachable => {
                        follows::wake_part(&shared, host, Part::Terminals);
                        crate::terminals::wake(&shared, host);
                    }
                    TermNotice::Disconnected => {}
                }
            }
        })
        .map(drop)
        .map_err(|error| PhoneError::Failed(error.to_string()))
}


/// The connection up to `host`, dialed now if none is, for a client to be made on.
fn connect(shared: &Weak<Shared>, host: DeviceId) -> io::Result<Up> {
    let shared = shared
        .upgrade()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "the phone stopped"))?;
    host::connect(&shared, host).map_err(io::Error::other)
}
