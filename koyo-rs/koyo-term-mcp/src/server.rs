//! The MCP server (`docs/app-control.md` 2): one handler for the whole app, whatever
//! transport carries it. Tools come from both catalogs, or the terminals' alone on a host with
//! no app. Terminal tools and resources are carried out through the executor on a daemon
//! connection made when first needed; app tools and resources go to the session's
//! [`Backend`](crate::Backend), and `app_launch` to the launcher. Both speak as the client that
//! named itself in `initialize`, unless `--client` names it.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use koyo_app_control::{APP_LAUNCH, ClientInfo, Hints};
use koyo_term_control::exec::{Done, Executor};
use koyo_term_control::{ClientKind, Connection, Hello, ProtocolError};
use parking_lot::Mutex;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, GetPromptRequestParams,
    GetPromptResponse, Implementation, ListPromptsResult, ListResourceTemplatesResult,
    ListResourcesResult, ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, ResourceContents, ServerCapabilities, ServerConfig,
    SubscribeRequestParams, SubscriptionFilter, Tool, UnsubscribeRequestParams,
};
use rmcp::service::{RequestContext, RoleServer, SubscriptionContext};
use rmcp::transport::IntoTransport;
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use serde_json::Value;

use crate::Config;
use crate::app::App;
use crate::backend::Connect;
use crate::guide;
use crate::launch::Launcher;
use crate::resources::{self, JSON, Uri};
use crate::subscriptions::subscribable;
use crate::tools;
use crate::watch::Watch;

/// One MCP session's server. The transport drops it when the session ends, and its daemon
/// connection ends with it.
pub struct Server {
    pub(crate) inner: Arc<Inner>,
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

pub(crate) struct Inner {
    pub(crate) config: Config,
    tools: Vec<Tool>,
    /// The executor on the daemon connection, made again when the daemon went away.
    executor: Mutex<Option<Arc<Executor>>>,
    /// The app, when the install has one.
    pub(crate) app: Option<Arc<App>>,
    pub(crate) watch: Arc<Watch>,
    /// The resources subscribed to with `resources/subscribe`, each with how many changes the
    /// watch had said when it was: it hears those said after.
    pub(crate) subscribed: Mutex<BTreeMap<Uri, u64>>,
    /// Whether updates are forwarded to those subscriptions yet.
    pub(crate) forwarding: Mutex<bool>,
}

/// How a server reaches the app: the backend `connect` makes for each session, and with a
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
        let app = app.map(|side| Arc::new(App::new(&side.connect, side.launcher, side.lists)));
        let listed = app.as_deref().map(|app| (app.lists(), app.launches()));
        Server {
            inner: Arc::new(Inner {
                tools: tools::list(&config.grants, listed),
                config,
                executor: Mutex::new(None),
                app,
                watch: Arc::new(Watch::new()),
                subscribed: Mutex::default(),
                forwarding: Mutex::new(false),
            }),
        }
    }
}

/// Koyo's server for a client it has nothing for: no tools, prompts or resources. A CLI Koyo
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
        let mut hello = Hello {
            cwd: self.config.cwd.clone(),
            ..Hello::new(ClientKind::Relay, client, self.config.release)
        };
        hello.client.session.clone_from(&self.config.session);
        let (inbox, events) = koyo_term_control::client::inbox();
        let (stream, read) = self.config.daemon.connect()?;
        let (connection, welcome) = Connection::over_read(stream, &read, &hello, inbox)
            .map_err(|error| crate::unreachable(&error))?;
        let executor = Arc::new(Executor::new(
            connection,
            welcome.actor,
            &self.config.grants,
        ));
        let watch = Arc::clone(&self.watch);
        let following = Arc::clone(&executor);
        let followed = std::thread::Builder::new()
            .name("mcp-events".into())
            .spawn(move || watch.follow(&events, &following));
        if let Err(error) = followed {
            log::warn!("couldn't start reading the daemon's events: {error}");
        }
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
    /// The executor, connecting on a blocking thread when there's none yet.
    pub(crate) async fn executor(
        &self,
        context: &RequestContext<RoleServer>,
    ) -> Result<Arc<Executor>, ErrorData> {
        let client = self.identity(context).name;
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || inner.executor(&client))
            .await
            .map_err(joined)?
            .map_err(resources::error)
    }

    /// Who the request comes from: `--client`, else the client's own name, else `agent`.
    pub(crate) fn identity(&self, context: &RequestContext<RoleServer>) -> ClientInfo {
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
        let capabilities = ServerCapabilities::builder()
            .enable_prompts()
            .enable_tools()
            .enable_resources()
            .enable_resources_subscribe()
            .enable_resources_list_changed()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(implementation(self.inner.config.release))
            .with_instructions(guide::instructions(self.inner.app.as_deref().map(App::lists)))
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

    fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListPromptsResult, ErrorData>> + Send + '_ {
        let prompts = guide::prompts(self.inner.app.is_some());
        std::future::ready(Ok(ListPromptsResult::with_all_items(prompts)))
    }

    fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<GetPromptResponse, ErrorData>> + Send + '_ {
        let prompt = guide::prompt(&request.name, self.inner.app.is_some());
        std::future::ready(prompt.map(Into::into))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let executor = self.executor(&context).await?;
        let terminals = tokio::task::spawn_blocking(move || resources::list(&executor))
            .await
            .map_err(joined)??;
        let mut listed = match self.inner.app {
            Some(_) => resources::app_resources(),
            None => Vec::new(),
        };
        listed.extend(terminals);
        Ok(ListResourcesResult::with_all_items(listed))
    }

    fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListResourceTemplatesResult, ErrorData>> + Send + '_ {
        let templates = ListResourceTemplatesResult::with_all_items(resources::templates());
        std::future::ready(Ok(templates))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let contents = match (Uri::parse(&request.uri), self.inner.app.clone()) {
            (Some(Uri::App(resource)), Some(app)) => {
                let client = self.identity(&context);
                let output = tokio::task::spawn_blocking(move || app.read(&client, resource))
                    .await
                    .map_err(joined)?
                    .map_err(|error| resources::app_error(&error))?;
                ResourceContents::text(output.to_string(), request.uri).with_mime_type(JSON)
            }
            (Some(Uri::App(_)), None) => {
                let message = format!("{} is the app's, and this host has none", request.uri);
                return Err(ErrorData::resource_not_found(message, None));
            }
            _ => {
                let executor = self.executor(&context).await?;
                tokio::task::spawn_blocking(move || resources::read(&executor, &request.uri))
                    .await
                    .map_err(joined)??
            }
        };
        Ok(ReadResourceResult::new(vec![contents]).into())
    }

    async fn subscribe(
        &self,
        request: SubscribeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        let uri = subscribable(&request.uri)?;
        self.forward(context.peer.clone());
        let since = self.inner.watch.said();
        let added = match self.inner.subscribed.lock().entry(uri.clone()) {
            Entry::Vacant(vacant) => {
                vacant.insert(since);
                true
            }
            Entry::Occupied(_) => false,
        };
        if added && let Err(error) = self.watch(vec![uri.clone()], false, &context).await {
            self.inner.subscribed.lock().remove(&uri);
            return Err(error);
        }
        Ok(())
    }

    async fn unsubscribe(
        &self,
        request: UnsubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        let uri = subscribable(&request.uri)?;
        let removed = self.inner.subscribed.lock().remove(&uri).is_some();
        if removed {
            self.unwatch(&[uri]).await;
        }
        Ok(())
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        let mut accepted = SubscriptionFilter::new();
        accepted.resources_list_changed = requested.resources_list_changed;
        accepted.resource_subscriptions = (requested.resource_subscriptions.as_ref()).map(|uris| {
            (uris.iter())
                .filter(|uri| subscribable(uri).is_ok())
                .cloned()
                .collect()
        });
        Some(accepted)
    }

    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        self.listen_until_cancelled(&context).await
    }
}

#[expect(clippy::needless_pass_by_value, reason = "it's `map_err`'s function")]
pub(crate) fn joined(error: tokio::task::JoinError) -> ErrorData {
    ErrorData::internal_error(error.to_string(), None)
}

/// The summary for the reader, then the structured answer, also as text.
fn success(done: Done) -> CallToolResult {
    tools::success(done.summary, done.structured)
}
