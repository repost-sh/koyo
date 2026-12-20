//! The window: its status, bringing it forward, its panels, and the Settings tab and the page
//! it shows.

use futures::channel::oneshot;
use gpui_kit::App;
use koyo_app_api::ControlError;
use koyo_app_api::ops::app::{
    AppStatusOutput, LayoutSetInput, LayoutState, McpStatus, Route, Selected, SettingsPage,
};

use super::{Exec, info, main_shell, try_update_shell, update_shell};
use crate::model::SettingsTab;
use crate::navigation::SettingsPage as Page;
use crate::settings;
use crate::shell::Shared;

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

/// Brings the window forward, opening it first when it's closed: then the answer comes once
/// its file is read and it's open, as it stands then.
pub(crate) fn focus(cx: &mut App) -> Exec<AppStatusOutput> {
    if main_shell(cx).is_some() {
        return Exec::Ready(focused(cx));
    }
    let (answer, answered) = oneshot::channel();
    crate::reopen_main_window(cx, move |opened, cx| {
        let focused = match opened {
            Ok(()) => focused(cx),
            Err(error) => Err(ControlError::internal(format!(
                "Koyo couldn't open its window: {error:#}"
            ))),
        };
        let _ = answer.send(focused);
    });
    Exec::Later(cx.spawn(async move |_| {
        answered.await.unwrap_or_else(|_| {
            Err(ControlError::internal("Koyo didn't open its window."))
        })
    }))
}

/// Brings the open window forward, and says how it stands.
fn focused(cx: &mut App) -> Result<AppStatusOutput, ControlError> {
    cx.activate(true);
    update_shell(cx, |_, window, _| window.activate_window())?;
    Ok(status(cx))
}

/// Opens or closes the panels, as `input` says.
pub(crate) fn layout_set(
    input: &LayoutSetInput,
    cx: &mut App,
) -> Result<LayoutState, ControlError> {
    let state = update_shell(cx, |shell, _, cx| {
        if let Some(open) = input.sidebar {
            shell.set_sidebar_open(open, cx);
        }
        if let Some(open) = input.bottom_panel {
            shell.set_bottom_panel_open(open, cx);
        }
        if let Some(open) = input.environment_panel {
            shell.set_environment_panel_open(open, cx);
        }
        LayoutState {
            sidebar_open: shell.sidebar_open(),
            bottom_panel_open: shell.bottom_panel_open(),
            environment_panel_open: shell.environment_panel_open(cx),
        }
    })?;
    Ok(state)
}

/// Opens the Settings tab on `page`, or picks it again if it's open: on the page it shows, or
/// the last one showed, with none asked for.
pub(crate) fn settings_open(
    page: Option<SettingsPage>,
    cx: &mut App,
) -> Result<AppStatusOutput, ControlError> {
    let page = match page {
        None => None,
        Some(SettingsPage::General) => Some(Page::General),
        Some(SettingsPage::Chat) => Some(Page::Chat),
        Some(SettingsPage::Accounts) => Some(Page::Accounts),
        Some(SettingsPage::Appearance) => Some(Page::Appearance),
        Some(SettingsPage::Browser) => Some(Page::Browser),
        Some(SettingsPage::Keyboard) => Some(Page::KeyboardShortcuts),
        Some(SettingsPage::About) => Some(Page::About),
        Some(SettingsPage::Mcp) => Some(Page::McpServer),
        Some(SettingsPage::AgentDesktop) => Some(Page::AgentDesktop),
        Some(SettingsPage::Devices) => Some(Page::Devices),
        Some(SettingsPage::RemoteAccess) => Some(Page::RemoteAccess),
        Some(SettingsPage::Acknowledgements) => Some(Page::Acknowledgements),
    };
    try_update_shell(cx, |shell, _, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.open_settings_page(shell.win, page, cx);
        });
        Ok(())
    })?;
    Ok(status(cx))
}

/// Closes the Settings tab: the tab it was shown over, if it was, shows again.
pub(crate) fn settings_close(cx: &mut App) -> Result<AppStatusOutput, ControlError> {
    update_shell(cx, |shell, _, cx| {
        shell.shared.update(cx, Shared::close_settings);
    })?;
    Ok(status(cx))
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
