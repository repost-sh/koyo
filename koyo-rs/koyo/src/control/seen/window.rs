//! The window as a whole, which names no worktree: how it stands, its panels, the Settings tab,
//! and Koyo's settings, which every caller's sight reaches.

use gpui_kit::App;
use koyo_app_control::ControlError;
use koyo_app_control::ops::app::{
    AppStatusOutput, LayoutSetInput, LayoutState, McpStatus, RightPanel, RightPanelChoice, Selected,
};

use super::{Seen, main_shell, try_update_shell, update_shell};
use crate::model::SettingsTab;
use crate::navigation::SettingsPage;
use crate::right_panel::View;
use crate::settings::{self, Settings};
use crate::shell::Shell;

/// The window as a whole, as a [`Seen`] lends it.
pub(crate) struct Whole<'s> {
    cx: &'s mut App,
}

impl Seen<'_> {
    /// The window as a whole: how it stands, its panels, the Settings tab, and Koyo's settings.
    pub fn window(&mut self) -> Whole<'_> {
        Whole { cx: self.cx }
    }
}

impl<'s> Whole<'s> {
    /// How the window stands, as `app_status` says it, with what's `selected` in it and this
    /// Mac's own facts, its MCP server and its data folder, to a caller lent them: as a closed
    /// window while it's closed.
    pub fn status(self, selected: Selected, this_mac: Option<(McpStatus, String)>) -> AppStatusOutput {
        let (mcp, data_dir) = this_mac.unzip();
        let closed = AppStatusOutput {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            window_open: false,
            focused: false,
            on_screen: false,
            route: "workspace".to_owned(),
            sidebar_open: false,
            right_panel: None,
            bottom_panel_open: false,
            selected: Selected::default(),
            mcp,
            data_dir,
        };
        let Some((window, shell)) = main_shell(self.cx) else {
            return closed;
        };
        let open = window.update(self.cx, |_, window, cx| {
            let shell = shell.read(cx);
            AppStatusOutput {
                window_open: true,
                focused: window.is_window_active(),
                on_screen: window.is_visible(),
                route: route(shell.workspace.settings_shown()),
                sidebar_open: shell.sidebar_open(),
                right_panel: right_panel(shell),
                bottom_panel_open: shell.bottom_panel_open(),
                selected,
                ..closed.clone()
            }
        });
        open.unwrap_or(closed)
    }

    /// Opens or closes the panels, as `input` says: how they stand then.
    pub fn layout(self, input: &LayoutSetInput) -> Result<LayoutState, ControlError> {
        update_shell(self.cx, |shell, _, cx| {
            if let Some(open) = input.sidebar {
                shell.set_sidebar_open(open, cx);
            }
            if let Some(open) = input.bottom_panel {
                shell.set_bottom_panel_open(open, cx);
            }
            match input.right_panel {
                Some(RightPanelChoice::Changes) => shell.show(View::Changes, cx),
                Some(RightPanelChoice::Files) => shell.show(View::Files, cx),
                Some(RightPanelChoice::Environment) => shell.show(View::Environment, cx),
                Some(RightPanelChoice::None) => shell.close_right_panel(cx),
                None => {}
            }
            LayoutState {
                sidebar_open: shell.sidebar_open(),
                right_panel: right_panel(shell),
                bottom_panel_open: shell.bottom_panel_open(),
            }
        })
    }

    /// Opens the Settings tab on `page`, or picks it again if it's open: on the page it shows,
    /// or the last one showed, with none asked for.
    pub fn open_settings(self, page: Option<SettingsPage>) -> Result<(), ControlError> {
        try_update_shell(self.cx, |shell, _, cx| {
            shell.open_settings_page(page, cx);
            Ok(())
        })
    }

    /// Closes the Settings tab: the tab it was shown over, if it was, shows again.
    pub fn close_settings(self) -> Result<(), ControlError> {
        update_shell(self.cx, |shell, _, cx| shell.close_settings(cx))
    }

    /// Koyo's settings, as they stand.
    pub fn settings(self) -> &'s Settings {
        settings::get(self.cx)
    }

    /// Changes Koyo's settings as `change` does.
    pub fn set_settings(self, change: impl FnOnce(&mut Settings)) {
        settings::update(self.cx, change);
    }
}

fn right_panel(shell: &Shell) -> Option<RightPanel> {
    let shown = shell.right_panel.shown_view().filter(|_| shell.has_right_panel());
    shown.map(|view| match view {
        View::Changes => RightPanel::Changes,
        View::Files => RightPanel::Files,
        View::Environment => RightPanel::Environment,
    })
}

/// What `app_status` says the window shows: the Settings tab's page while it's shown, as
/// `settings:<page>`, and `workspace` otherwise.
fn route(settings: Option<&SettingsTab>) -> String {
    match settings.map(SettingsTab::page) {
        None => "workspace".to_owned(),
        Some(page) => format!(
            "settings:{}",
            match page {
                SettingsPage::General => "general",
                SettingsPage::Chat => "chat",
                SettingsPage::Accounts => "accounts",
                SettingsPage::Editor => "editor",
                SettingsPage::Languages => "languages",
                SettingsPage::Appearance => "appearance",
                SettingsPage::Browser => "browser",
                SettingsPage::KeyboardShortcuts => "keyboard",
                SettingsPage::McpServer => "mcp",
                SettingsPage::AgentDesktop => "agent_desktop",
                SettingsPage::Devices => "devices",
                SettingsPage::RemoteAccess => "remote_access",
                SettingsPage::About => "about",
            }
        ),
    }
}
