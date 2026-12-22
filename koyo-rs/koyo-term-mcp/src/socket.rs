//! The app side of an MCP session ([`Relay`]): one connection to the running app with its
//! session, made on the first app call and made again when the app went away. Calls share it at
//! once, so a long `browser_wait` never holds up a read. The connection is what the session's
//! [`Connect`] opens: the app's control socket on this machine, a container's door, every call
//! naming the chat it's for, or, for the app's own MCP server over HTTP, a pipe to the app
//! in-process.

use std::sync::Arc;

use koyo_app_api::rpc::{self, Answered, Client};
use koyo_app_api::{CallError, ClientInfo, Command, Introduction, RequestId};
use koyo_daemon::DaemonDir;
use koyo_rpc::channel::Pipe;
use parking_lot::Mutex;

use crate::contained::Door;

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

/// One MCP session's way into the app. The client it speaks for is named on its first call;
/// later calls of the same session keep that identity. Each call waits for the app, so it's
/// made on a blocking thread.
pub(crate) struct Relay {
    connect: Connect,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The connection, while there is one; a closed one is replaced on the next use.
    client: Option<Arc<Client>>,
    /// Who the session speaks for, from its first call.
    identity: Option<ClientInfo>,
}

impl Relay {
    /// The relay of a session that reaches the app as `connect` does.
    pub(crate) fn new(connect: Connect) -> Relay {
        Relay {
            connect,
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
        self.client(client)?.command(command, request_id)
    }

    /// The live connection, connecting first when there's none or the app went away, for the
    /// client `named` on the session's first call. The lock is held while connecting, so calls
    /// made meanwhile wait for the one connection rather than each asking the person to allow
    /// the client.
    fn client(&self, named: &ClientInfo) -> Result<Arc<Client>, CallError> {
        let mut state = self.state.lock();
        if let Some(client) = state.client.as_ref().filter(|client| !client.is_closed()) {
            return Ok(Arc::clone(client));
        }
        state.client = None;
        let identity = state.identity.get_or_insert_with(|| named.clone()).clone();
        let client = Arc::new((self.connect)(&identity)?);
        state.client = Some(Arc::clone(&client));
        Ok(client)
    }
}
