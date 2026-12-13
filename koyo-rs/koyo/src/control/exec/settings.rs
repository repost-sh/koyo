//! The settings an operation may read and change: an allowlist, camelCase. The projects in
//! the sidebar are the project operations', and the control policy is the person's alone,
//! so neither is here; nor are the themes' gradients or the language server tables. The folder
//! new worktrees go in is this machine's host's own setting, read from what it said last and
//! changed through its workspace service.

use std::path::PathBuf;

use gpui_kit::Task;
use koyo_app_control::ControlError;
use koyo_app_control::ops::settings::{
    AddressBar, Appearance, BranchPrefix, Devtools, DevtoolsDock, LoosePages, SaveScope,
    SettingsSetInput, SettingsValues, Tabs,
};
use koyo_workspace_control::{ClientError, Facts};
use serde_json::Value;

use super::{Exec, output};
use crate::control::seen::info;
use crate::control::seen::{Later, Mac, Seen};
use crate::hosts::{Host, Hosts};
use crate::browser::{DOCK_MIN, Dock};
use crate::place::HostId;
use crate::settings::{self, Settings};
use crate::theme::{self, ThemePreference};
use crate::workspace_service;

/// The allowlisted settings as they stand, the folder new worktrees go in as `facts`, what this
/// machine's host said of itself last, says: none while it's the host's default, or unknown.
pub(crate) fn values(settings: &Settings, facts: Option<&Facts>) -> SettingsValues {
    SettingsValues {
        appearance: match settings.appearance {
            ThemePreference::System => Appearance::System,
            ThemePreference::Light => Appearance::Light,
            ThemePreference::Dark => Appearance::Dark,
        },
        tabs: settings.tabs.into(),
        address_bar: settings.address_bar.into(),
        loose_pages: match settings.loose_pages {
            settings::LoosePages::PerSpace => LoosePages::PerSpace,
            settings::LoosePages::Shared => LoosePages::Shared,
        },
        preview_files: settings.preview_files,
        save_scope: match settings.save_scope {
            settings::SaveScope::Shown => SaveScope::Shown,
            settings::SaveScope::All => SaveScope::All,
        },
        inlay_hints: settings.inlay_hints,
        semantic_colouring: settings.semantic_colouring,
        sidebar_open_on_launch: settings.sidebar_open_on_launch,
        worktrees_dir: (facts.filter(|facts| facts.worktrees_dir_chosen))
            .map(|facts| facts.worktrees_dir.display().to_string()),
        branch_prefix: match &settings.branch_prefix {
            settings::BranchPrefix::GitHubUser => BranchPrefix::GithubUser,
            settings::BranchPrefix::Custom(prefix) => BranchPrefix::Custom(prefix.clone()),
            settings::BranchPrefix::None => BranchPrefix::None,
        },
        most_language_servers: (settings.most_language_servers)
            .map(|most| u32::try_from(most).unwrap_or(u32::MAX)),
        stop_idle_language_servers: settings.stop_idle_language_servers,
        sidebar_width: info::decimal(settings.sidebar_width()),
        devtools: Devtools {
            dock: match settings.devtools.dock {
                Dock::Bottom => DevtoolsDock::Bottom,
                Dock::Left => DevtoolsDock::Left,
                Dock::Right => DevtoolsDock::Right,
                Dock::Detached => DevtoolsDock::Detached,
            },
            height: info::decimal(settings.devtools.height),
            width: info::decimal(settings.devtools.width),
        },
    }
}

/// The allowlisted settings, as `settings_get` answers them.
pub(crate) fn get(seen: &mut Seen) -> Result<Value, ControlError> {
    let facts = seen.mac().ok().and_then(this_facts);
    output(&values(seen.window().settings(), facts.as_ref()))
}

/// What this Mac's host said of itself last, which says where its new worktrees go.
fn this_facts(mac: Mac<'_>) -> Option<Facts> {
    workspace_service::facts(&HostId::This, mac.app()).cloned()
}

/// A size in pixels from the input, refused outside `min..=max`.
fn pixels(name: &str, value: f64, min: f32, max: f32) -> Result<f32, ControlError> {
    if value.is_finite() && value >= f64::from(min) && value <= f64::from(max) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked to be within a few thousand"
        )]
        Ok(value as f32)
    } else {
        Err(ControlError::invalid_input(format!(
            "`{name}` is between {min} and {max} pixels."
        )))
    }
}

/// Refuses the fields of `input` no setting takes: a relative worktrees folder, an empty
/// custom prefix, a limit of no language servers.
fn check(input: &SettingsSetInput) -> Result<(), ControlError> {
    if let Some(Some(dir)) = &input.worktrees_dir
        && !PathBuf::from(dir).is_absolute()
    {
        return Err(ControlError::invalid_input(
            "`worktreesDir` is an absolute path, or null for the default.",
        ));
    }
    if let Some(BranchPrefix::Custom(prefix)) = &input.branch_prefix
        && prefix.trim().is_empty()
    {
        return Err(ControlError::invalid_input(
            "A custom branch prefix can't be empty; pass `\"none\"` for no prefix.",
        ));
    }
    if input.most_language_servers == Some(Some(0)) {
        return Err(ControlError::invalid_input(
            "`mostLanguageServers` is at least 1, or null for no limit.",
        ));
    }
    Ok(())
}

/// Applies the layout's choices an input names, each left as it is where it's `None`: where the
/// tabs and the address bar go, and the unpinned pages.
fn arrange(
    tabs: Option<Tabs>,
    bar: Option<AddressBar>,
    pages: Option<LoosePages>,
    settings: &mut Settings,
) {
    if let Some(tabs) = tabs {
        settings.tabs = tabs.into();
    }
    if let Some(bar) = bar {
        settings.address_bar = bar.into();
    }
    if let Some(pages) = pages {
        settings.loose_pages = match pages {
            LoosePages::PerSpace => settings::LoosePages::PerSpace,
            LoosePages::Shared => settings::LoosePages::Shared,
        };
    }
}

/// Changes the settings `input` names, all or none, and answers the settings after: the folder new
/// worktrees go in once this machine's host has it.
pub(crate) fn set(seen: &mut Seen, input: SettingsSetInput) -> Result<Exec, ControlError> {
    check(&input)?;
    let worktrees_dir = input.worktrees_dir.clone();
    let sidebar_width = (input.sidebar_width)
        .map(|width| {
            pixels(
                "sidebarWidth",
                width,
                theme::SIDEBAR_MIN_WIDTH,
                theme::SIDEBAR_MAX_WIDTH,
            )
        })
        .transpose()?;
    let devtools = input.devtools.unwrap_or_default();
    let height = (devtools.height)
        .map(|height| pixels("devtools.height", height, DOCK_MIN, 4000.))
        .transpose()?;
    let width = (devtools.width)
        .map(|width| pixels("devtools.width", width, DOCK_MIN, 4000.))
        .transpose()?;
    seen.window().set_settings(|settings| {
        if let Some(appearance) = input.appearance {
            settings.appearance = match appearance {
                Appearance::System => ThemePreference::System,
                Appearance::Light => ThemePreference::Light,
                Appearance::Dark => ThemePreference::Dark,
            };
        }
        arrange(input.tabs, input.address_bar, input.loose_pages, settings);
        if let Some(scope) = input.save_scope {
            settings.save_scope = match scope {
                SaveScope::Shown => settings::SaveScope::Shown,
                SaveScope::All => settings::SaveScope::All,
            };
        }
        let switches = [
            (input.preview_files, &mut settings.preview_files),
            (input.inlay_hints, &mut settings.inlay_hints),
            (input.semantic_colouring, &mut settings.semantic_colouring),
            (
                input.sidebar_open_on_launch,
                &mut settings.sidebar_open_on_launch,
            ),
            (
                input.stop_idle_language_servers,
                &mut settings.stop_idle_language_servers,
            ),
        ];
        for (asked, switch) in switches {
            if let Some(on) = asked {
                *switch = on;
            }
        }
        if let Some(prefix) = input.branch_prefix {
            settings.branch_prefix = match prefix {
                BranchPrefix::GithubUser => settings::BranchPrefix::GitHubUser,
                BranchPrefix::Custom(prefix) => {
                    settings::BranchPrefix::Custom(prefix.trim().to_owned())
                }
                BranchPrefix::None => settings::BranchPrefix::None,
            };
        }
        if let Some(most) = input.most_language_servers {
            settings.most_language_servers =
                most.map(|most| usize::try_from(most).unwrap_or(usize::MAX));
        }
        if let Some(width) = sidebar_width {
            settings.sidebar_width = width;
        }
        if let Some(dock) = devtools.dock {
            settings.devtools.dock = match dock {
                DevtoolsDock::Bottom => Dock::Bottom,
                DevtoolsDock::Left => Dock::Left,
                DevtoolsDock::Right => Dock::Right,
                DevtoolsDock::Detached => Dock::Detached,
            };
        }
        if let Some(height) = height {
            settings.devtools.height = height;
        }
        if let Some(width) = width {
            settings.devtools.width = width;
        }
    });
    match worktrees_dir {
        Some(dir) => Ok(Exec::Later(set_worktrees_dir(seen, dir.map(PathBuf::from)))),
        None => Ok(Exec::Ready(get(seen))),
    }
}

/// Has this Mac's host put new worktrees in `dir`, or its default with none, and answers the
/// settings once it said where they go now: a folder of this Mac's, so through its Mac.
fn set_worktrees_dir(seen: &mut Seen, dir: Option<PathBuf>) -> Task<Result<Value, ControlError>> {
    let host = HostId::This;
    let mac = match seen.mac() {
        Ok(mac) => mac,
        Err(refused) => return Task::ready(Err(refused)),
    };
    let blocks = mac.blocks();
    let cx = mac.app();
    let Some(client) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
        let unreached = ControlError::internal(workspace_service::unreached());
        return Task::ready(Err(unreached));
    };
    let setting = blocks.spawn(cx.background_executor(), move |_| {
        client.set_worktrees_dir(dir.as_deref())?;
        client.facts()
    });
    seen.later(async move |later: &mut Later| {
        let facts = setting
            .await
            .map_err(|error: ClientError| ControlError::internal(error.to_string()))?;
        later.update(|seen| {
            workspace_service::told_facts(host, facts, seen.mac()?.app());
            get(seen)
        })
    })
}

impl From<settings::Tabs> for Tabs {
    fn from(tabs: settings::Tabs) -> Tabs {
        match tabs {
            settings::Tabs::TopRail => Tabs::TopRail,
            settings::Tabs::Sidebar => Tabs::Sidebar,
        }
    }
}

impl From<Tabs> for settings::Tabs {
    fn from(tabs: Tabs) -> settings::Tabs {
        match tabs {
            Tabs::TopRail => settings::Tabs::TopRail,
            Tabs::Sidebar => settings::Tabs::Sidebar,
        }
    }
}

impl From<settings::AddressBar> for AddressBar {
    fn from(bar: settings::AddressBar) -> AddressBar {
        match bar {
            settings::AddressBar::Page => AddressBar::Page,
            settings::AddressBar::Sidebar => AddressBar::Sidebar,
        }
    }
}

impl From<AddressBar> for settings::AddressBar {
    fn from(bar: AddressBar) -> settings::AddressBar {
        match bar {
            AddressBar::Page => settings::AddressBar::Page,
            AddressBar::Sidebar => settings::AddressBar::Sidebar,
        }
    }
}
