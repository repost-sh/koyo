//! The window: its status, bringing it forward, its panels, and the Settings tab and the page
//! it shows.

use gpui_kit::App;
use koyo_app_api::ops::app::{AppStatusOutput, McpStatus, Route, Selected, SettingsPage};

use super::{info, main_shell};
use crate::model::SettingsTab;
use crate::navigation::SettingsPage as Page;
use crate::settings;

/// What the window shows, as `app_status` answers it.
pub(crate) fn status(cx: &mut App) -> AppStatusOutput {
    let closed = AppStatusOutput {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        window_open: false,
        focused: false,
        on_screen: false,
        route: Route::Workspace,
        sidebar_open: false,
        bottom_panel_open: false,
        environment_panel_open: false,
        selected: Selected::default(),
        mcp: {
            let http = super::super::http_state(cx);
            McpStatus {
                http: http.url.is_some(),
                url: http.url,
            }
        },
        data_dir: (settings::data_dir())
            .map(|dir| dir.display().to_string())
            .unwrap_or_default(),
    };
    let Some((window, shell)) = main_shell(cx) else {
        return closed;
    };
    let open = window.update(cx, |_, window, cx| {
        let shell = shell.read(cx);
        let workspace = &shell.shared.read(cx).workspace;
        AppStatusOutput {
            window_open: true,
            focused: window.is_window_active(),
            on_screen: window.is_visible(),
            route: route(shell.shared.read(cx).workspace.settings_shown(shell.win)),
            sidebar_open: shell.sidebar_open(),
            bottom_panel_open: shell.bottom_panel_open(),
            environment_panel_open: shell.environment_panel_open(cx),
            selected: Selected {
                project: workspace.project(shell.win).map(info::project_path),
                worktree: (workspace.branch(shell.win))
                    .map(|unit| unit.worktree.path.display().to_string()),
                pane: shell.shared.read(cx).focused_pane(shell.win, window, cx),
            },
            ..closed.clone()
        }
    });
    open.unwrap_or(closed)
}

/// What `app_status` says the window shows: the Settings tab's page while it's shown, and the
/// workspace otherwise.
fn route(settings: Option<&SettingsTab>) -> Route {
    match settings.map(SettingsTab::page) {
        None => Route::Workspace,
        Some(page) => Route::Settings(match page {
            Page::General => SettingsPage::General,
            Page::Chat => SettingsPage::Chat,
            Page::Accounts => SettingsPage::Accounts,
            Page::Appearance => SettingsPage::Appearance,
            Page::Browser => SettingsPage::Browser,
            Page::Terminal => SettingsPage::Terminal,
            Page::KeyboardShortcuts => SettingsPage::Keyboard,
            Page::McpServer => SettingsPage::Mcp,
            Page::AgentDesktop => SettingsPage::AgentDesktop,
            Page::Devices => SettingsPage::Devices,
            Page::RemoteAccess => SettingsPage::RemoteAccess,
            Page::About => SettingsPage::About,
            Page::Acknowledgements => SettingsPage::Acknowledgements,
        }),
    }
}
