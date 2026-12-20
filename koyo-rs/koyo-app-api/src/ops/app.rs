//! The app and its window: status, focus, the panels, the settings pages; and the
//! relay's own `app_launch`, which answers without the app.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::shared::{NoInput, PaneId};
use crate::{Hints, Operation, Scope};

/// The stdio relay's own tool, answered without the app and so not in the
/// [`catalog`](crate::catalog): it starts Koyo and waits up to 30 seconds for its socket.
pub const APP_LAUNCH: &str = "app_launch";
/// [`APP_LAUNCH`]'s title.
pub const APP_LAUNCH_TITLE: &str = "Launch Koyo";
/// [`APP_LAUNCH`]'s description.
pub const APP_LAUNCH_DESCRIPTION: &str = "Starts Koyo when it isn't running and waits up to 30 seconds for it to answer. Call it when another tool fails app_not_running.";

/// A page of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SettingsPage {
    General,
    Chat,
    Accounts,
    Appearance,
    Browser,
    Keyboard,
    Mcp,
    AgentDesktop,
    Devices,
    RemoteAccess,
    About,
    Acknowledgements,
}

impl SettingsPage {
    /// Every page, in the order Settings lists them.
    pub const ALL: [SettingsPage; 12] = [
        SettingsPage::General,
        SettingsPage::Chat,
        SettingsPage::Accounts,
        SettingsPage::Appearance,
        SettingsPage::Browser,
        SettingsPage::Keyboard,
        SettingsPage::Mcp,
        SettingsPage::AgentDesktop,
        SettingsPage::Devices,
        SettingsPage::RemoteAccess,
        SettingsPage::About,
        SettingsPage::Acknowledgements,
    ];

    /// Its name, as serialized.
    pub fn id(self) -> &'static str {
        match self {
            SettingsPage::General => "general",
            SettingsPage::Chat => "chat",
            SettingsPage::Accounts => "accounts",
            SettingsPage::Appearance => "appearance",
            SettingsPage::Browser => "browser",
            SettingsPage::Keyboard => "keyboard",
            SettingsPage::Mcp => "mcp",
            SettingsPage::AgentDesktop => "agent_desktop",
            SettingsPage::Devices => "devices",
            SettingsPage::RemoteAccess => "remote_access",
            SettingsPage::About => "about",
            SettingsPage::Acknowledgements => "acknowledgements",
        }
    }
}

/// What the window shows: `workspace`, or `settings:<page>` as its JSON says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Route {
    /// The workspace: the selected worktree.
    Workspace,
    /// Settings, on this page.
    Settings(SettingsPage),
}

impl From<Route> for String {
    fn from(route: Route) -> String {
        match route {
            Route::Workspace => "workspace".to_owned(),
            Route::Settings(page) => format!("settings:{}", page.id()),
        }
    }
}

impl TryFrom<String> for Route {
    type Error = String;

    fn try_from(said: String) -> Result<Route, String> {
        if said == "workspace" {
            return Ok(Route::Workspace);
        }
        (said.strip_prefix("settings:"))
            .and_then(|id| SettingsPage::ALL.into_iter().find(|page| page.id() == id))
            .map(Route::Settings)
            .ok_or_else(|| format!("no route is {said}"))
    }
}

/// What the window has selected.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Selected {
    /// The selected project's main checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The selected worktree's checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    /// The pane the person is in: the one with the keyboard, or that had it last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneId>,
}

/// The MCP server's HTTP endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    /// Whether the HTTP endpoint is on (Settings → MCP server).
    pub http: bool,
    /// Its address, while it's on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// The window's panels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LayoutState {
    /// Whether the sidebar is open.
    pub sidebar_open: bool,
    /// Whether the bottom panel is open.
    pub bottom_panel_open: bool,
    /// Whether the selected worktree's Environment panel is open.
    pub environment_panel_open: bool,
}

/// What the app and its window are doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the window's switches, one field each"
)]
pub struct AppStatusOutput {
    /// Koyo's version.
    pub version: String,
    /// Whether the window is open.
    pub window_open: bool,
    /// Whether the window has the system's focus.
    pub focused: bool,
    /// Whether the window is on screen: not minimized, on another desktop or wholly covered.
    /// While it isn't, it draws nothing, so a tab it shows isn't drawn either.
    #[serde(default = "super::shared::yes")]
    pub on_screen: bool,
    /// What the window shows: `workspace`, or `settings:<page>`.
    #[schemars(with = "String")]
    pub route: Route,
    /// Whether the sidebar is open.
    pub sidebar_open: bool,
    /// Whether the bottom panel is open.
    pub bottom_panel_open: bool,
    /// Whether the selected worktree's Environment panel is open.
    pub environment_panel_open: bool,
    /// What is selected.
    pub selected: Selected,
    /// The MCP server's HTTP endpoint.
    pub mcp: McpStatus,
    /// The app's data folder.
    pub data_dir: String,
}

fn status_summary(output: &AppStatusOutput) -> String {
    let window = match (output.window_open, output.focused) {
        (false, _) => "window closed",
        (true, false) => "window open",
        (true, true) => "window focused",
    };
    let shown = output
        .selected
        .worktree
        .as_deref()
        .or(output.selected.project.as_deref())
        .unwrap_or("nothing selected");
    format!(
        "Koyo {}, {window}, showing {} ({shown})",
        output.version,
        String::from(output.route)
    )
}

/// `app_status`: what the window shows.
#[derive(Debug)]
pub struct AppStatus;

impl Operation for AppStatus {
    const NAME: &'static str = "app_status";
    const TITLE: &'static str = "Read app status";
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "What Koyo's window shows: its version, whether the window is open, focused and on screen (not minimized or on another desktop), the route (workspace or a settings page), the panels, the selected project, worktree and pane, the MCP server's address and the data folder. Start here.";
    const HINTS: Hints = Hints::READ;
    type Input = NoInput;
    type Output = AppStatusOutput;

    fn summary(output: &AppStatusOutput) -> String {
        status_summary(output)
    }
}

/// `app_focus`: bring the window forward.
#[derive(Debug)]
pub struct AppFocus;

impl Operation for AppFocus {
    const NAME: &'static str = "app_focus";
    const TITLE: &'static str = "Focus the window";
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Brings Koyo's window forward, opening it when it's closed. Answers the app's status after.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = NoInput;
    type Output = AppStatusOutput;

    fn summary(output: &AppStatusOutput) -> String {
        status_summary(output)
    }
}

/// What `layout_set` changes; absent fields stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayoutSetInput {
    /// Open (true) or close (false) the sidebar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<bool>,
    /// Open (true) or close (false) the selected worktree's Environment panel, which a worktree
    /// in Cloud setting its project's environment up has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_panel: Option<bool>,
    /// Open (true) or close (false) the bottom panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_panel: Option<bool>,
}

/// `layout_set`: the panels.
#[derive(Debug)]
pub struct LayoutSet;

impl Operation for LayoutSet {
    const NAME: &'static str = "layout_set";
    const TITLE: &'static str = "Set the layout";
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Opens or closes the sidebar, the bottom panel and the selected worktree's Environment panel (only a worktree in Cloud setting its project's environment up has one; each keeps its own). Fields left out stay as they are.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = LayoutSetInput;
    type Output = LayoutState;

    fn summary(output: &LayoutState) -> String {
        let open = |open: bool| if open { "open" } else { "closed" };
        let environment = if output.environment_panel_open {
            ", Environment panel open"
        } else {
            ""
        };
        format!(
            "Sidebar {}, bottom panel {}{environment}",
            open(output.sidebar_open),
            open(output.bottom_panel_open),
        )
    }
}

/// Which settings page to open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsOpenInput {
    /// The page; the one last shown, else `general`, when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<SettingsPage>,
}

/// `settings_open`: show Settings.
#[derive(Debug)]
pub struct SettingsOpen;

impl Operation for SettingsOpen {
    const NAME: &'static str = "settings_open";
    const TITLE: &'static str = "Open settings";
    const SUBJECT: &'static [&'static str] = &["page"];
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Shows Settings in the window, on a page: general, chat, accounts, appearance, browser, keyboard, mcp, agent_desktop, devices or about. Only shows them; settings_set changes them.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = SettingsOpenInput;
    type Output = AppStatusOutput;

    fn summary(output: &AppStatusOutput) -> String {
        status_summary(output)
    }
}

/// `settings_close`: back to the workspace.
#[derive(Debug)]
pub struct SettingsClose;

impl Operation for SettingsClose {
    const NAME: &'static str = "settings_close";
    const TITLE: &'static str = "Close settings";
    const SCOPE: Scope = Scope::Navigate;
    const DESCRIPTION: &'static str = "Leaves Settings for the workspace.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = NoInput;
    type Output = AppStatusOutput;

    fn summary(output: &AppStatusOutput) -> String {
        status_summary(output)
    }
}
