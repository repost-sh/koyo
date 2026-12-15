//! The app side of an MCP session ([`Relay`]): one connection to the running app with its
//! session, made on the first app call or subscription and made again when the app went away.
//! Calls share it at once, so a long `browser_wait` never holds up a read. Each of the app's
//! resources the session subscribes to is followed on the same connection, its latest state
//! kept, which a read of the resource answers, and each state after the first told as a change
//! of it; a new connection follows them again before anything else uses it. The connection is
//! what the session's [`Connect`] opens: the app's control socket on this machine, a container's
//! door, every call naming the chat it's for, or, for the app's own MCP server over HTTP, a pipe
//! to the app in-process.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koyo_app_api::rpc::{self, Answered, Client};
use koyo_app_api::{CallError, ClientInfo, Command, Introduction, RequestId};
use koyo_daemon::DaemonDir;
use koyo_rpc::channel::Pipe;
use parking_lot::Mutex;
use serde_json::Value;

use crate::contained::Door;
use crate::resources::{AppResource, Followed};

/// How a session reaches the app: a connection to it, the session opened as the client named
/// by the session's first call.
pub type Connect = Arc<dyn Fn(&ClientInfo) -> Result<Client, CallError> + Send + Sync>;

/// Connects each MCP session to the app whose control folder is `folder`, as a client named by
/// the session's first call, with the terminal, worktree and working folder this process runs in
/// (`KOYO_TERMINAL`, `KOYO_WORKTREE`, its cwd). A folder that couldn't be found is every app
/// call's answer.
pub fn on_socket(folder: Result<DaemonDir, CallError>) -> Connect {
    Arc::new(move |client| {
        let stream = rpc::reach(&folder.clone()?)?;
        Client::open(stream, Introduction::from_env(client.clone()))
    })
}

/// Connects each MCP session to the app of the window that acts for the door's chat, through the
/// door, as a client named by the session's first call: what else it says of itself isn't read,
/// as the app makes its caller from the chat the door's gateway passed on.
pub fn through_door(door: Door) -> Connect {
    Arc::new(move |client| door.app(Introduction::new(client.clone())))
}

/// Connects each MCP session to the app at the other end of the pipes `dial` opens, as a client
/// named by the session's first call and nothing else: how the app's own MCP server over HTTP
/// reaches it in-process.
pub fn piped(dial: impl Fn() -> Result<Pipe, CallError> + Send + Sync + 'static) -> Connect {
    Arc::new(move |client| Client::open(dial()?, Introduction::new(client.clone())))
}

/// What a relay tells its session besides answers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Notice {
    /// A followed resource changed.
    Changed(AppResource),
    /// The connection ended, as the error says; nothing more arrives on it.
    Lost(CallError),
}

/// Where a relay says what the resources it follows do, and that its connection ended. It's
/// called on the runtime's threads and never blocks.
pub(crate) type NoticeSink = Arc<dyn Fn(Notice) + Send + Sync>;

/// One MCP session's way into the app. The client it speaks for is named on its first call;
/// later calls of the same session keep that identity. Each call waits for the app, so it's
/// made on a blocking thread.
pub(crate) struct Relay {
    connect: Connect,
    sink: NoticeSink,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The connection, while there is one; a closed one is replaced on the next use.
    client: Option<Arc<Client>>,
    /// Who the session speaks for, from its first call.
    identity: Option<ClientInfo>,
    /// What the session follows, on every connection it makes, and its follow on this one.
    followed: BTreeMap<AppResource, Box<dyn Followed>>,
}

impl Relay {
    /// The relay of a session that reaches the app as `connect` does, telling `sink` what the
    /// resources it follows do.
    pub(crate) fn new(connect: Connect, sink: NoticeSink) -> Relay {
        Relay {
            connect,
            sink,
            state: Mutex::default(),
        }
    }

    /// Runs `command` for `client` and answers its output with its summary. `request_id` makes
    /// a changing call safe to repeat.
    ///
    /// # Errors
    /// The app's error, or why the app couldn't be reached (`app_not_running`, retryable,
    /// when nothing answers).
    pub(crate) fn call(
        &self,
        client: &ClientInfo,
        request_id: Option<&RequestId>,
        command: Command,
    ) -> Result<Answered, CallError> {
        let connection = self.client(&mut self.state.lock(), Some(client))?;
        connection.command(command, request_id)
    }

    /// `resource` for `client`: its latest state while it's followed, else read now.
    ///
    /// # Errors
    /// As [`Relay::call`].
    pub(crate) fn read(&self, client: &ClientInfo, resource: AppResource) -> Result<Value, CallError> {
        let connection = {
            let mut state = self.state.lock();
            let connection = self.client(&mut state, Some(client))?;
            let latest = (state.followed.get(&resource)).and_then(|followed| followed.latest());
            if let Some(latest) = latest {
                return Ok(latest?);
            }
            connection
        };
        resource.read(&connection)
    }

    /// Follows `resources` as well, for `client`; their changes go to the sink, as
    /// [`Notice::Changed`].
    ///
    /// # Errors
    /// The app's refusal, or why the app couldn't be reached.
    pub(crate) fn subscribe(
        &self,
        client: &ClientInfo,
        resources: &[AppResource],
    ) -> Result<(), CallError> {
        let mut state = self.state.lock();
        let connection = self.client(&mut state, Some(client))?;
        let new: BTreeSet<AppResource> = (resources.iter().copied())
            .filter(|resource| !state.followed.contains_key(resource))
            .collect();
        for resource in new {
            let followed = self.follow(&connection, resource)?;
            state.followed.insert(resource, followed);
        }
        Ok(())
    }

    /// Stops following `resources`.
    pub(crate) fn unsubscribe(&self, resources: &[AppResource]) {
        (self.state.lock().followed).retain(|resource, _| !resources.contains(resource));
    }

    /// Follows the same resources again after the sink heard [`Notice::Lost`], connecting again
    /// first. Ok when nothing is followed.
    ///
    /// # Errors
    /// The app's refusal, or why the app couldn't be reached.
    pub(crate) fn resubscribe(&self) -> Result<(), CallError> {
        let mut state = self.state.lock();
        if state.followed.is_empty() {
            return Ok(());
        }
        self.client(&mut state, None).map(drop)
    }

    /// The live connection, connecting first when there's none or the app went away. A new
    /// connection follows the session's resources before it's used. The lock is held while
    /// connecting, so calls made meanwhile wait for the one connection rather than each
    /// asking the person to allow the client.
    fn client(
        &self,
        state: &mut State,
        named: Option<&ClientInfo>,
    ) -> Result<Arc<Client>, CallError> {
        if let Some(client) = state.client.as_ref().filter(|client| !client.is_closed()) {
            return Ok(Arc::clone(client));
        }
        state.client = None;
        if state.identity.is_none() {
            state.identity = named.cloned();
        }
        let Some(identity) = state.identity.clone() else {
            return Err(CallError::app_not_running());
        };
        let client = Arc::new((self.connect)(&identity)?);
        self.watch(&client);
        let resources: Vec<AppResource> = state.followed.keys().copied().collect();
        for resource in resources {
            let followed = self.follow(&client, resource)?;
            state.followed.insert(resource, followed);
        }
        state.client = Some(Arc::clone(&client));
        Ok(client)
    }

    /// Tells the sink once `client`'s connection ended: nothing more comes on it.
    fn watch(&self, client: &Client) {
        let (closed, sink) = (client.closed(), Arc::clone(&self.sink));
        match koyo_rpc::runtime() {
            Ok(runtime) => drop(runtime.spawn(async move {
                closed.await;
                sink(Notice::Lost(CallError::connection_lost()));
            })),
            Err(error) => log::warn!("couldn't watch the app's connection: {error}"),
        }
    }

    /// Follows `resource` on `client`, each state after the first told the sink as its change.
    fn follow(&self, client: &Client, resource: AppResource) -> Result<Box<dyn Followed>, CallError> {
        let sink = Arc::clone(&self.sink);
        resource.follow(client, move || sink(Notice::Changed(resource)))
    }
}
