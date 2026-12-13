//! The window: its status, its panels, and the Settings tab and the page it shows, each as a
//! caller sees the window; bringing it forward, which is this Mac's (`focus`).

mod focus;

use koyo_app_control::ControlError;
use koyo_app_control::ops::app::{AppStatusOutput, LayoutSetInput, McpStatus, SettingsPage};
use serde_json::Value;

use super::output;
use crate::control::http_state;
use crate::control::seen::{Mac, Seen};
use crate::navigation::SettingsPage as Page;
use crate::settings;

pub(crate) use focus::focus;

/// What the window shows, as `app_status` answers it.
pub(crate) fn status(seen: &mut Seen) -> AppStatusOutput {
    let this_mac = seen.mac().ok().map(this_mac);
    let selected = seen.selected();
    seen.window().status(selected, this_mac)
}

/// What `app_status` says of this Mac's own, to a caller lent it: its MCP server, and its data
/// folder.
fn this_mac(mac: Mac<'_>) -> (McpStatus, String) {
    let http = http_state(mac.app());
    let mcp = McpStatus {
        http: http.url.is_some(),
        url: http.url,
    };
    let data_dir = (settings::data_dir())
        .map(|dir| dir.display().to_string())
        .unwrap_or_default();
    (mcp, data_dir)
}

/// [`status`] as JSON.
pub(crate) fn status_value(seen: &mut Seen) -> Result<Value, ControlError> {
    output(&status(seen))
}

/// Opens or closes the panels, as `input` says.
pub(crate) fn layout_set(seen: &mut Seen, input: &LayoutSetInput) -> Result<Value, ControlError> {
    output(&seen.window().layout(input)?)
}

/// Opens the Settings tab on `page`, or picks it again if it's open: on the page it shows, or
/// the last one showed, with none asked for.
pub(crate) fn settings_open(
    seen: &mut Seen,
    page: Option<SettingsPage>,
) -> Result<Value, ControlError> {
    let page = match page {
        None => None,
        Some(SettingsPage::General) => Some(Page::General),
        Some(SettingsPage::Chat) => Some(Page::Chat),
        Some(SettingsPage::Accounts) => Some(Page::Accounts),
        Some(SettingsPage::Appearance) => Some(Page::Appearance),
        Some(SettingsPage::Editor) => Some(Page::Editor),
        Some(SettingsPage::Languages) => Some(Page::Languages),
        Some(SettingsPage::Browser) => Some(Page::Browser),
        Some(SettingsPage::Keyboard) => Some(Page::KeyboardShortcuts),
        Some(SettingsPage::About) => Some(Page::About),
        Some(SettingsPage::Mcp) => Some(Page::McpServer),
        Some(SettingsPage::AgentDesktop) => Some(Page::AgentDesktop),
        Some(SettingsPage::Devices) => Some(Page::Devices),
    };
    seen.window().open_settings(page)?;
    status_value(seen)
}

/// Closes the Settings tab: the tab it was shown over, if it was, shows again.
pub(crate) fn settings_close(seen: &mut Seen) -> Result<Value, ControlError> {
    seen.window().close_settings()?;
    status_value(seen)
}
