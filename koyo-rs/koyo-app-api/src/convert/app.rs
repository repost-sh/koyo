//! The window, what clients did and the accounts (`app.proto`), and the requests of every
//! operation that takes nothing.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{all, chosen, enumerated, enumeration, given, number, read_all};
use crate::ops::accounts::{
    AccountWindow, ClaudeAccount, ClaudeAccountsListOutput, GoogleAccountInfo,
    GoogleAccountsListOutput,
};
use crate::ops::activity::{
    ActivityDecision, ActivityEntry, ActivityError, ActivityKind, ActivityListInput,
    ActivityListOutput, Caller,
};
use crate::ops::app::{
    AppStatusOutput, LayoutSetInput, LayoutState, McpStatus, Route, Selected, SettingsOpenInput,
    SettingsPage,
};
use crate::ops::shared::NoInput;

said_as!(
    NoInput {} in GetAppStatusRequest,
    FollowAppStatusRequest,
    FollowProjectsRequest,
    FollowSettingsRequest,
    FocusAppRequest,
    CloseSettingsRequest,
    ListClaudeAccountsRequest,
    ListGoogleAccountsRequest,
    GetSettingsRequest,
    ListProjectsRequest,
    ListPagesRequest,
    ListDesktopWindowsRequest,
    ReturnDesktopFocusRequest,
    ListDevicesRequest,
);

enumeration!(SettingsPage {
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
});

impl From<AppStatusOutput> for pb::AppStatus {
    fn from(value: AppStatusOutput) -> Self {
        pb::AppStatus {
            version: value.version,
            window_open: value.window_open,
            focused: value.focused,
            on_screen: value.on_screen,
            route: Some(pb::Route {
                shows: Some(match value.route {
                    Route::Workspace => pb::route::Shows::Workspace(pb::Workspace {}),
                    Route::Settings(page) => {
                        pb::route::Shows::Settings(i32::from(pb::SettingsPage::from(page)))
                    }
                }),
            }),
            panels: Some(pb::Panels {
                sidebar: value.sidebar_open,
                bottom_panel: value.bottom_panel_open,
                environment_panel: value.environment_panel_open,
            }),
            selected: Some(pb::Selected {
                project: value.selected.project.unwrap_or_default(),
                worktree: value.selected.worktree.unwrap_or_default(),
                pane: value.selected.pane.unwrap_or_default(),
            }),
            mcp: Some(pb::McpServer {
                http: value.mcp.http,
                url: value.mcp.url.unwrap_or_default(),
            }),
            data_dir: value.data_dir,
        }
    }
}

impl TryFrom<pb::AppStatus> for AppStatusOutput {
    type Error = Invalid;

    fn try_from(value: pb::AppStatus) -> Result<Self, Invalid> {
        let route = match required(required(value.route, "the route")?.shows, "the route")? {
            pb::route::Shows::Workspace(pb::Workspace {}) => Route::Workspace,
            pb::route::Shows::Settings(page) => {
                Route::Settings(enumerated::<pb::SettingsPage, _>(page, "a settings page")?)
            }
        };
        let panels = required(value.panels, "the panels")?;
        let selected = required(value.selected, "what's selected")?;
        let mcp = required(value.mcp, "the MCP server")?;
        Ok(AppStatusOutput {
            version: value.version,
            window_open: value.window_open,
            focused: value.focused,
            on_screen: value.on_screen,
            route,
            sidebar_open: panels.sidebar,
            bottom_panel_open: panels.bottom_panel,
            environment_panel_open: panels.environment_panel,
            selected: Selected {
                project: given(selected.project),
                worktree: given(selected.worktree),
                pane: given(selected.pane),
            },
            mcp: McpStatus {
                http: mcp.http,
                url: given(mcp.url),
            },
            data_dir: value.data_dir,
        })
    }
}

said_as!(
    AppStatusOutput => status in GetAppStatusResponse,
    FocusAppResponse,
    OpenSettingsResponse,
    CloseSettingsResponse,
    FollowAppStatusResponse,
);

impl TryFrom<LayoutSetInput> for pb::SetLayoutRequest {
    type Error = Invalid;

    fn try_from(value: LayoutSetInput) -> Result<Self, Invalid> {
        Ok(pb::SetLayoutRequest {
            sidebar: value.sidebar,
            bottom_panel: value.bottom_panel,
            environment_panel: value.environment_panel,
        })
    }
}

impl TryFrom<pb::SetLayoutRequest> for LayoutSetInput {
    type Error = Invalid;

    fn try_from(value: pb::SetLayoutRequest) -> Result<Self, Invalid> {
        Ok(LayoutSetInput {
            sidebar: value.sidebar,
            environment_panel: value.environment_panel,
            bottom_panel: value.bottom_panel,
        })
    }
}

impl From<LayoutState> for pb::SetLayoutResponse {
    fn from(value: LayoutState) -> Self {
        pb::SetLayoutResponse {
            panels: Some(pb::Panels {
                sidebar: value.sidebar_open,
                bottom_panel: value.bottom_panel_open,
                environment_panel: value.environment_panel_open,
            }),
        }
    }
}

impl TryFrom<pb::SetLayoutResponse> for LayoutState {
    type Error = Invalid;

    fn try_from(value: pb::SetLayoutResponse) -> Result<Self, Invalid> {
        let panels = required(value.panels, "the panels")?;
        Ok(LayoutState {
            sidebar_open: panels.sidebar,
            bottom_panel_open: panels.bottom_panel,
            environment_panel_open: panels.environment_panel,
        })
    }
}

impl TryFrom<SettingsOpenInput> for pb::OpenSettingsRequest {
    type Error = Invalid;

    fn try_from(value: SettingsOpenInput) -> Result<Self, Invalid> {
        Ok(pb::OpenSettingsRequest {
            page: number::<_, pb::SettingsPage>(value.page),
        })
    }
}

impl TryFrom<pb::OpenSettingsRequest> for SettingsOpenInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenSettingsRequest) -> Result<Self, Invalid> {
        Ok(SettingsOpenInput {
            page: chosen::<pb::SettingsPage, _>(value.page, "a settings page")?,
        })
    }
}

impl TryFrom<ActivityListInput> for pb::ListActivityRequest {
    type Error = Invalid;

    fn try_from(value: ActivityListInput) -> Result<Self, Invalid> {
        Ok(pb::ListActivityRequest {
            limit: value.limit.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::ListActivityRequest> for ActivityListInput {
    type Error = Invalid;

    fn try_from(value: pb::ListActivityRequest) -> Result<Self, Invalid> {
        Ok(ActivityListInput {
            limit: given(value.limit),
        })
    }
}

impl From<ActivityListOutput> for pb::ListActivityResponse {
    fn from(value: ActivityListOutput) -> Self {
        pb::ListActivityResponse {
            entries: all(value.entries),
            only_yours: value.only_yours,
        }
    }
}

impl TryFrom<pb::ListActivityResponse> for ActivityListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListActivityResponse) -> Result<Self, Invalid> {
        Ok(ActivityListOutput {
            entries: read_all(value.entries)?,
            only_yours: value.only_yours,
        })
    }
}

enumeration!(ActivityDecision => Decision {
    Allowed => Allowed,
    Denied => Denied,
    TimedOut => TimedOut,
});

impl From<Caller> for pb::Caller {
    fn from(value: Caller) -> Self {
        pb::Caller {
            who: Some(match value {
                Caller::Client(name) => pb::caller::Who::Client(name),
                Caller::Terminal(handle) => pb::caller::Who::Terminal(handle),
                Caller::Chat(id) => pb::caller::Who::Chat(id),
                Caller::Device(key) => pb::caller::Who::Device(key),
            }),
        }
    }
}

impl TryFrom<pb::Caller> for Caller {
    type Error = Invalid;

    fn try_from(value: pb::Caller) -> Result<Self, Invalid> {
        Ok(match required(value.who, "who called")? {
            pb::caller::Who::Client(name) => Caller::Client(name),
            pb::caller::Who::Terminal(handle) => Caller::Terminal(handle),
            pb::caller::Who::Chat(id) => Caller::Chat(id),
            pb::caller::Who::Device(key) => Caller::Device(key),
        })
    }
}

impl From<ActivityEntry> for pb::ActivityEntry {
    fn from(value: ActivityEntry) -> Self {
        let decision = number::<_, pb::Decision>(value.decision);
        let operation = value.operation.unwrap_or_default();
        let kind = match value.kind {
            ActivityKind::Call => pb::activity_entry::Kind::Call(pb::ActivityCall {
                operation,
                outcome: match (value.summary, value.error) {
                    (_, Some(error)) => {
                        Some(pb::activity_call::Outcome::Error(pb::ActivityError {
                            code: i32::from(pb::ErrorCode::from(error.code)),
                            message: error.message,
                        }))
                    }
                    (summary, None) => summary.map(pb::activity_call::Outcome::Summary),
                },
            }),
            ActivityKind::Approval => pb::activity_entry::Kind::Approval(pb::Approval { decision }),
            ActivityKind::Confirmation => {
                pb::activity_entry::Kind::Confirmation(pb::Confirmation {
                    operation,
                    question: value.question.unwrap_or_default(),
                    decision,
                })
            }
        };
        pb::ActivityEntry {
            at_ms: value.at,
            caller: Some(value.client.into()),
            kind: Some(kind),
        }
    }
}

impl TryFrom<pb::ActivityEntry> for ActivityEntry {
    type Error = Invalid;

    fn try_from(value: pb::ActivityEntry) -> Result<Self, Invalid> {
        let decided = |decision| chosen::<pb::Decision, ActivityDecision>(decision, "a decision");
        let mut entry = ActivityEntry {
            at: value.at_ms,
            client: required(value.caller, "who called")?.try_into()?,
            kind: ActivityKind::Call,
            operation: None,
            summary: None,
            error: None,
            question: None,
            decision: None,
        };
        match required(value.kind, "what happened")? {
            pb::activity_entry::Kind::Call(call) => {
                entry.operation = given(call.operation);
                match call.outcome {
                    Some(pb::activity_call::Outcome::Summary(summary)) => {
                        entry.summary = Some(summary);
                    }
                    Some(pb::activity_call::Outcome::Error(error)) => {
                        entry.error = Some(ActivityError {
                            code: enumerated::<pb::ErrorCode, _>(error.code, "an error's code")?,
                            message: error.message,
                        });
                    }
                    None => {}
                }
            }
            pb::activity_entry::Kind::Approval(approval) => {
                entry.kind = ActivityKind::Approval;
                entry.decision = decided(approval.decision)?;
            }
            pb::activity_entry::Kind::Confirmation(confirmation) => {
                entry.kind = ActivityKind::Confirmation;
                entry.operation = given(confirmation.operation);
                entry.question = given(confirmation.question);
                entry.decision = decided(confirmation.decision)?;
            }
        }
        Ok(entry)
    }
}

impl From<AccountWindow> for pb::UsageWindow {
    fn from(value: AccountWindow) -> Self {
        pb::UsageWindow {
            name: value.name,
            percent: value.percent,
            resets_at_ms: value.resets_at.unwrap_or_default(),
            ahead_of_pace: value.ahead_of_pace,
        }
    }
}

impl From<pb::UsageWindow> for AccountWindow {
    fn from(value: pb::UsageWindow) -> Self {
        AccountWindow {
            name: value.name,
            percent: value.percent,
            resets_at: given(value.resets_at_ms),
            ahead_of_pace: value.ahead_of_pace,
        }
    }
}

impl From<ClaudeAccountsListOutput> for pb::ListClaudeAccountsResponse {
    fn from(value: ClaudeAccountsListOutput) -> Self {
        pb::ListClaudeAccountsResponse {
            accounts: (value.accounts.into_iter())
                .map(|account| pb::ClaudeAccount {
                    email: account.email,
                    in_use: account.in_use,
                    token_expires_at_ms: account.token_expires_at.unwrap_or_default(),
                    windows: all(account.windows),
                    read_at_ms: account.read_at.unwrap_or_default(),
                })
                .collect(),
        }
    }
}

impl TryFrom<pb::ListClaudeAccountsResponse> for ClaudeAccountsListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListClaudeAccountsResponse) -> Result<Self, Invalid> {
        Ok(ClaudeAccountsListOutput {
            accounts: (value.accounts.into_iter())
                .map(|account| ClaudeAccount {
                    email: account.email,
                    in_use: account.in_use,
                    token_expires_at: given(account.token_expires_at_ms),
                    windows: all(account.windows),
                    read_at: given(account.read_at_ms),
                })
                .collect(),
        })
    }
}

impl From<GoogleAccountsListOutput> for pb::ListGoogleAccountsResponse {
    fn from(value: GoogleAccountsListOutput) -> Self {
        pb::ListGoogleAccountsResponse {
            tracking: value.tracking_enabled,
            accounts: (value.accounts.into_iter())
                .map(|account| pb::GoogleAccount {
                    id: account.id,
                    label: account.label,
                    email: account.email.unwrap_or_default(),
                    plan: account.plan.unwrap_or_default(),
                    active: account.active,
                    windows: all(account.windows),
                    read_at_ms: account.read_at.unwrap_or_default(),
                })
                .collect(),
            note: value.note.unwrap_or_default(),
        }
    }
}

impl TryFrom<pb::ListGoogleAccountsResponse> for GoogleAccountsListOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListGoogleAccountsResponse) -> Result<Self, Invalid> {
        Ok(GoogleAccountsListOutput {
            tracking_enabled: value.tracking,
            accounts: (value.accounts.into_iter())
                .map(|account| GoogleAccountInfo {
                    id: account.id,
                    label: account.label,
                    email: given(account.email),
                    plan: given(account.plan),
                    active: account.active,
                    windows: all(account.windows),
                    read_at: given(account.read_at_ms),
                })
                .collect(),
            note: given(value.note),
        })
    }
}
