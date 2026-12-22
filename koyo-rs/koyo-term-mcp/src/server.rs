//! The MCP server (`docs/app-control.md` 2): one handler for the whole app, whatever
//! transport carries it. Tools come from both catalogs, or the terminals' alone on a host with
//! no app. Terminal tools are carried out through the executor on a daemon connection made when
//! first needed; app tools go to the app over the session's own ([`App`]), and `app_launch` to
//! the launcher. Both speak as the client that named itself in `initialize`, unless `--client`
//! names it.

use std::sync::Arc;

use koyo_app_api::{APP_LAUNCH, ClientInfo, Hints};
use koyo_term_control::exec::{Done, Executor};
use koyo_term_control::{ClientKind, Connection, Hello, ProtocolError};
use parking_lot::Mutex;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::IntoTransport;
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::Value;

use crate::Config;
use crate::app::App;
use crate::guide;
use crate::launch::Launcher;
use crate::socket::Connect;
use crate::tools;

/// One MCP session's server. The transport drops it when the session ends, and its daemon
/// connection ends with it.
pub struct Server {
    inner: Arc<Inner>,
}

impl Drop for Server {
    /// Shuts the daemon connection down, so the daemon lets go of what it keeps for this
    /// session (its pins, its leases): the threads that read the connection hold it open
    /// otherwise, and an HTTP session's end isn't the process's.
    fn drop(&mut self) {
        if let Some(executor) = self.inner.executor.lock().take() {
            executor.disconnect();
        }
    }
}

struct Inner {
    config: Config,
    tools: Vec<Tool>,
    /// The executor on the daemon connection, made again when the daemon went away.
    executor: Mutex<Option<Arc<Executor>>>,
    /// The app, when the install has one.
    app: Option<App>,
}

/// How a server reaches the app: each session as `connect` connects it, and with a
/// `launcher` (the stdio relay) `app_launch` is listed and starts the app; without one (the
/// app's own HTTP server, or in a container) it isn't. `lists` says which of its operations.
pub struct AppSide {
    pub connect: Connect,
    pub launcher: Option<Launcher>,
    pub lists: Lists,
}

/// Which of the app's operations a server lists, and so carries out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lists {
    /// Every one, as for a chat or an agent on this Mac.
    Every,
    /// Those of Koyo's own, for a chat on a server: none that reaches beyond Koyo into the
    /// Mac's simulators or agent desktop ([`Hints::open_world`]), as a server has neither.
    OnAServer,
}

impl Lists {
    /// Whether an operation that behaves as `hints` say is listed.
    pub fn lists(self, hints: Hints) -> bool {
        match self {
            Lists::Every => true,
            Lists::OnAServer => !hints.open_world,
        }
    }
}

impl Server {
    /// A session's server: the terminals `config` reaches, with its grants, and the app as
    /// `app` reaches it; with none, as on a host with no app, the terminals alone.
    pub fn new(config: Config, app: Option<AppSide>) -> Server {
        let app = app.map(|side| App::new(side.connect, side.launcher, side.lists));
        let listed = app.as_ref().map(|app| (app.lists(), app.launches()));
        Server {
            inner: Arc::new(Inner {
                tools: tools::list(&config.grants, listed),
                config,
                executor: Mutex::new(None),
                app,
            }),
        }
    }
}

/// Koyo's server for a client it has nothing for: no tools. A CLI Koyo
/// is installed in for its chats starts the server in every session, and one that isn't a
/// chat's is served this (`koyo mcp --chat`), as Koyo's `release`.
pub(crate) struct NoTools {
    pub(crate) release: &'static str,
}

impl ServerHandler for NoTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(implementation(self.release))
    }
}

/// Who the server says it is: Koyo, the `release` it came with.
fn implementation(release: &str) -> Implementation {
    Implementation::new("koyo", release).with_title("Koyo")
}

/// Serves `server` on `transport` until the client goes.
pub async fn serve<S, T, E, A>(server: S, transport: T) -> Result<(), String>
where
    S: ServerHandler,
    T: IntoTransport<RoleServer, E, A>,
    E: std::error::Error + Send + Sync + 'static,
{
    let running = (server.serve(transport).await)
        .map_err(|error| format!("the client didn't start: {error}"))?;
    running
        .waiting()
        .await
        .map(drop)
        .map_err(|error| format!("the server stopped: {error}"))
}

impl Inner {
    /// The executor, connecting first when there's none or the daemon went away.
    fn executor(&self, client: &str) -> Result<Arc<Executor>, ProtocolError> {
        let mut slot = self.executor.lock();
        if let Some(executor) = slot.as_ref().filter(|executor| !executor.is_closed()) {
            return Ok(Arc::clone(executor));
        }
        let hello = Hello {
            cwd: self.config.cwd.clone(),
            ..Hello::new(ClientKind::Relay, client, self.config.release)
        };
        let pipe = self.config.daemon.connect()?;
        let (connection, _) =
            Connection::on(pipe, &hello).map_err(|error| crate::unreachable(&error))?;
        let actor = connection.welcome().actor.clone();
        let executor = Arc::new(Executor::new(connection, actor, &self.config.grants));
        *slot = Some(Arc::clone(&executor));
        Ok(executor)
    }

    /// Carries out the listed tool `name`: a terminal tool through the terminals' executor,
    /// any other through the app.
    fn call(&self, client: &ClientInfo, name: &str, args: Value) -> CallToolResult {
        if let Some(app) = &self.app
            && !tools::is_terminal(name)
        {
            return app.call(client, name, args);
        }
        match self
            .executor(&client.name)
            .and_then(|executor| executor.call(name, args))
        {
            Ok(done) => success(done),
            Err(error) => tools::terminal_failure(&error),
        }
    }
}

impl Server {
    /// Who the request comes from: `--client`, else the client's own name, else `agent`.
    fn identity(&self, context: &RequestContext<RoleServer>) -> ClientInfo {
        let peer = context.client_info();
        let name = (self.inner.config.client.clone())
            .or_else(|| peer.as_ref().map(|peer| peer.name.clone()))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "agent".to_owned());
        let version = peer.map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |p| p.version);
        ClientInfo { name, version }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(implementation(self.inner.config.release))
            .with_instructions(guide::instructions(self.inner.app.as_ref().map(App::lists)))
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        let tools = self.inner.tools.clone();
        std::future::ready(Ok(ListToolsResult::with_all_items(tools)))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.inner
            .tools
            .iter()
            .find(|tool| tool.name == name)
            .cloned()
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let client = self.identity(&context);
        let name = request.name.into_owned();
        if self.get_tool(&name).is_none() {
            let message = format!("Unknown tool: {name}");
            return Err(ErrorData::invalid_params(message, None));
        }
        if name == APP_LAUNCH
            && let Some(app) = &self.inner.app
            && let Some(launched) = app.launch().await
        {
            return Ok(launched.into());
        }
        let args = request.arguments.map_or(Value::Null, Value::Object);
        let inner = Arc::clone(&self.inner);
        let result = tokio::task::spawn_blocking(move || inner.call(&client, &name, args))
            .await
            .map_err(joined)?;
        Ok(result.into())
    }
}

#[expect(clippy::needless_pass_by_value, reason = "it's `map_err`'s function")]
fn joined(error: tokio::task::JoinError) -> ErrorData {
    ErrorData::internal_error(error.to_string(), None)
}

/// The summary for the reader, then the structured answer, also as text.
fn success(done: Done) -> CallToolResult {
    tools::success(done.summary, done.structured)
}
