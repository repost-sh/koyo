//! What the end-to-end tests share: a real `rmcp` client over an in-memory duplex to the
//! server, and the app's stand-in on a real control folder in the workspace's `target/tmp`
//! (`koyo_app_api::stand_in`), which welcomes every client, answers calls as the test says
//! and tells what it was asked; `door` stands in for a container's door and a terminal daemon
//! behind it. Nothing here starts the real app or the terminal daemon. Each test file declares
//! it as `#[cfg(test)] pub mod common;`, so the lints' leave for tests reaches it and the
//! helpers a file leaves unused aren't dead code.

pub mod door;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use koyo_app_api::Scope as AppScope;
use koyo_app_api::ops::app::{AppStatusOutput, McpStatus, Route, Selected};
use koyo_app_api::ops::project::ProjectListOutput;
use koyo_app_api::ops::settings::{
    AddressBar, Appearance, BranchPrefix, Devtools, DevtoolsDock, LoosePages, SettingsValues, Tabs,
};
use koyo_app_api::ops::tab::{PersonsTabs, TabListOutput};
use koyo_app_api::rpc::control_folder;
use koyo_app_api::rpc::Follow;
use koyo_app_api::stand_in::{Answer, Call, Heard, StandIn};
use koyo_daemon::DaemonDir;
use koyo_term_control::catalog::Scope;
use koyo_term_control::{DaemonCommand, OwnDaemon, TermDir};
use koyo_term_mcp::{AppSide, Config, Launcher, Lists, Reach, Server, on_socket, serve};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, ClientRequest,
    Implementation, ProtocolVersion, Request, ResourceUpdatedNotificationParam,
    SubscribeRequestParams, UnsubscribeRequestParams,
};
use rmcp::service::{ClientServiceExt as _, NotificationContext, RoleClient, RunningService};
use rmcp::{ClientHandler, ClientLifecycleMode};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// How long a test waits for something the app or the client should hear.
pub const HEARING: Duration = Duration::from_secs(20);

/// The MCP client's name in `initialize`.
pub const CLIENT: &str = "e2e-client";

/// A fresh, empty folder in the workspace's `target/tmp`, named short so socket paths in it
/// stay well under the limit. Not `CARGO_TARGET_TMPDIR`, which a shared build folder may put
/// outside the checkout.
///
/// # Panics
/// When the folder can't be made.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tmp")
        .join(format!("mcp-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The app's control folder when `dir` is its data folder.
pub fn folder(dir: &Path) -> DaemonDir {
    control_folder(dir)
}

/// The server's terminal side, on a daemon folder in `dir` and a daemon that can't start,
/// so a test that reached for the terminals would fail rather than start one.
pub fn config(dir: &Path) -> Config {
    let command = DaemonCommand::binary(dir.join("no-daemon"));
    Config {
        daemon: Reach::Own(OwnDaemon::new(TermDir::at(dir.join("term")), command)),
        grants: Scope::AGENT.to_vec(),
        cwd: None,
        session: None,
        client: None,
        release: "0",
    }
}

/// The app whose control folder is `folder`, with `launcher` answering `app_launch`.
pub fn app(folder: &DaemonDir, launcher: Option<Launcher>) -> AppSide {
    AppSide {
        connect: on_socket(Ok(folder.clone())),
        launcher,
        lists: Lists::Every,
    }
}

/// The stdio relay's server on the app whose control folder is `folder`, with `launcher`
/// answering `app_launch`.
pub fn relay(dir: &Path, folder: &DaemonDir, launcher: Option<Launcher>) -> Server {
    Server::new(config(dir), Some(app(folder, launcher)))
}

/// What the app answers when a test says nothing else: the window's status for what answers
/// with it, no projects and no tabs, the settings a new Koyo has, and nothing for the rest.
///
/// # Panics
/// Never: the states are the app's own types.
pub fn answers(call: &Call) -> Value {
    match call.operation {
        "app_status" | "app_focus" | "settings_open" | "settings_close" => {
            serde_json::to_value(status()).unwrap()
        }
        "project_list" => serde_json::to_value(ProjectListOutput {
            projects: Vec::new(),
            spaces: Vec::new(),
            shown_space: 1,
        })
        .unwrap(),
        "tab_list" => serde_json::to_value(TabListOutput {
            worktrees: Vec::new(),
            persons: Some(PersonsTabs::default()),
        })
        .unwrap(),
        "settings_get" => serde_json::to_value(settings()).unwrap(),
        _ => json!({}),
    }
}

/// The app answering every call as [`answers`] does.
pub fn answering() -> Answer {
    Arc::new(|call| Ok(answers(call)))
}

/// A window's status: open and in front, showing the home page, with nothing selected.
fn status() -> AppStatusOutput {
    AppStatusOutput {
        version: "9.9.0".into(),
        window_open: true,
        focused: true,
        on_screen: true,
        route: Route::Workspace,
        sidebar_open: true,
        bottom_panel_open: false,
        environment_panel_open: false,
        selected: Selected::default(),
        mcp: McpStatus {
            http: false,
            url: None,
        },
        data_dir: "/data".into(),
    }
}

/// The settings as a new Koyo has them.
fn settings() -> SettingsValues {
    SettingsValues {
        appearance: Appearance::System,
        tabs: Tabs::TopRail,
        address_bar: AddressBar::Page,
        loose_pages: LoosePages::PerSpace,
        sidebar_open_on_launch: true,
        worktrees_dir: None,
        branch_prefix: BranchPrefix::GithubUser,
        sidebar_width: 240.0,
        devtools: Devtools {
            dock: DevtoolsDock::Bottom,
            height: 320.0,
            width: 480.0,
        },
        dark_theme: "ayu-dark".to_owned(),
        light_theme: "ayu-light".to_owned(),
    }
}

/// The app's stand-in, as the tests drive it.
pub struct App(StandIn);

impl App {
    /// The stand-in on `folder`, welcoming every client with the read and navigate scopes and
    /// answering as `answer` says.
    ///
    /// # Panics
    /// When the folder can't be claimed.
    pub fn start(folder: &DaemonDir, answer: Answer) -> App {
        let grant = vec![AppScope::Read, AppScope::Navigate];
        App(StandIn::start(folder, grant, answer).unwrap())
    }

    /// What the app is asked next.
    ///
    /// # Panics
    /// When nothing comes within [`HEARING`].
    pub fn next(&self) -> Heard {
        self.0.next_within(HEARING).unwrap()
    }

    /// The next call the app is asked, after the session when one opens first.
    ///
    /// # Panics
    /// When nothing comes within [`HEARING`], or something else does.
    pub fn next_call(&self) -> Call {
        loop {
            match self.next() {
                Heard::Call(call) => return call,
                Heard::Open(_) => {}
                Heard::Follow(read) => panic!("expected a call, heard a follow of {read}"),
            }
        }
    }

    /// The read whose states the next follow the app is asked for are, after the session when
    /// one opens first.
    ///
    /// # Panics
    /// When nothing comes within [`HEARING`], or something else does.
    pub fn next_follow(&self) -> &'static str {
        loop {
            match self.next() {
                Heard::Follow(read) => return read,
                Heard::Open(_) => {}
                Heard::Call(call) => panic!("expected a follow, heard {call:?}"),
            }
        }
    }

    /// Whether the app is asked nothing more for a moment.
    pub fn nothing_asked(&self) -> bool {
        self.0.next_within(Duration::from_millis(300)).is_none()
    }

    /// Has every follow of `Op` sent its state again, as the app does when it changed.
    pub fn push<Op: Follow>(&self) {
        self.0.push::<Op>();
    }

    /// Stops it: it lets the folder go and ends every connection, as a quitting app does.
    pub fn stop(mut self) {
        self.0.stop();
    }
}

/// An MCP client that hands over the URIs of `notifications/resources/updated`.
pub struct Recorder {
    config: ClientConfig,
    updates: UnboundedSender<String>,
}

impl ClientHandler for Recorder {
    fn get_info(&self) -> ClientConfig {
        self.config.clone()
    }

    async fn on_resource_updated(
        &self,
        params: ResourceUpdatedNotificationParam,
        _context: NotificationContext<RoleClient>,
    ) {
        let _ = self.updates.send(params.uri);
    }
}

pub type Session = RunningService<RoleClient, Recorder>;

/// A client named [`CLIENT`] on `version` (`initialize` up to 2025-11-25, `server/discover`
/// from 2026-07-28 on) in a session with `server`, and the resource updates it hears.
///
/// # Panics
/// When the session doesn't start.
pub async fn connect(
    server: Server,
    version: ProtocolVersion,
) -> (Session, UnboundedReceiver<String>) {
    let (server_io, client_io) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { serve(server, server_io).await });
    let (updates, heard) = unbounded_channel();
    let config = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new(CLIENT, "9.9"),
    )
    .with_protocol_version(version.clone());
    let lifecycle = if version.has_initialize() {
        ClientLifecycleMode::Initialize
    } else {
        ClientLifecycleMode::Discover {
            preferred_versions: vec![version],
        }
    };
    let session = Recorder { config, updates }
        .serve_with_lifecycle(client_io, lifecycle)
        .await
        .unwrap();
    (session, heard)
}

/// The next thing `heard` hears.
///
/// # Panics
/// When nothing comes within [`HEARING`].
pub async fn next<T>(heard: &mut UnboundedReceiver<T>) -> T {
    tokio::time::timeout(HEARING, heard.recv())
        .await
        .unwrap()
        .unwrap()
}

/// Calls tool `name` with `arguments`, an object.
///
/// # Panics
/// When `arguments` isn't an object or the call can't be made.
pub async fn call(session: &Session, name: &str, arguments: Value) -> CallToolResult {
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    let request = CallToolRequestParams::new(name.to_owned()).with_arguments(arguments);
    session.peer().call_tool(request).await.unwrap()
}

/// The text blocks of `result`.
pub fn texts(result: &CallToolResult) -> Vec<String> {
    (result.content.iter())
        .filter_map(|content| content.as_text().map(|text| text.text.clone()))
        .collect()
}

/// The structured error of a failed result.
///
/// # Panics
/// When the result isn't an error with structured content.
pub fn failure(result: &CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.structured_content.clone().unwrap()
}

/// `resources/subscribe`, or `resources/unsubscribe` when not `on`.
///
/// # Panics
/// When the server refuses.
pub async fn legacy(session: &Session, uri: &str, on: bool) {
    let request = if on {
        ClientRequest::SubscribeRequest(Request::new(SubscribeRequestParams::new(uri)))
    } else {
        ClientRequest::UnsubscribeRequest(Request::new(UnsubscribeRequestParams::new(uri)))
    };
    session.peer().send_request(request).await.unwrap();
}
