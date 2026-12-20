//! The allowlisted settings (`docs/app-control.md` 5, Settings). The list is closed on
//! purpose: the projects (the project tools change them) and the control policy
//! (`externalControl`, the person's alone) are never read or written here.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};

use super::shared::NoInput;
use crate::{Hints, Operation, Scope};

/// Light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    /// Follow the system.
    System,
    Light,
    Dark,
}

/// Whose the unpinned pages are, the pages after the pinned ones that are no worktree's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoosePages {
    /// Each space lists its own.
    PerSpace,
    /// Every space lists them all.
    Shared,
}

/// Where every tab is (`docs/layout.md`, Tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tabs {
    /// Across the top rail.
    TopRail,
    /// Down the sidebar.
    Sidebar,
}

/// Where the address of the page shown is, with back, forward and reload (`docs/layout.md`,
/// Address bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AddressBar {
    /// In each page's own toolbar.
    Page,
    /// In a field at the top of the sidebar.
    Sidebar,
}

/// What new worktrees' branches are named under: `"githubUser"`, `"none"`, or
/// `{"custom": "<prefix>"}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BranchPrefix {
    /// The GitHub username git's config or the GitHub CLI knows; none if neither does.
    GithubUser,
    /// A prefix of one's own.
    Custom(String),
    /// No prefix.
    None,
}

/// Where a page's `DevTools` open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DevtoolsDock {
    Bottom,
    Left,
    Right,
    /// In a pane of their own.
    Detached,
}

/// Where a page's `DevTools` open, and the room they take docked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Devtools {
    /// `bottom`, `left`, `right` or `detached`.
    pub dock: DevtoolsDock,
    /// Their height at the bottom of a page, in points.
    pub height: f64,
    /// Their width at a side of a page, in points.
    pub width: f64,
}

/// A change to where `DevTools` open; absent fields stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevtoolsChange {
    /// `bottom`, `left`, `right` or `detached`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dock: Option<DevtoolsDock>,
    /// Their height at the bottom of a page, in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Their width at a side of a page, in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

/// The allowlisted settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettingsValues {
    /// `system`, `light` or `dark`.
    pub appearance: Appearance,
    /// Where every tab is: `top_rail` or `sidebar`.
    pub tabs: Tabs,
    /// Where the address bar is: `page` or `sidebar`.
    pub address_bar: AddressBar,
    /// Whose the unpinned pages are: each space's (`per_space`) or every space's (`shared`).
    pub loose_pages: LoosePages,
    /// Whether the sidebar is open when Koyo starts.
    pub sidebar_open_on_launch: bool,
    /// Where new worktrees go, a folder per project; null for `~/koyo/workspaces`.
    pub worktrees_dir: Option<String>,
    /// What new branches are named under.
    pub branch_prefix: BranchPrefix,
    /// The sidebar's width, in points.
    pub sidebar_width: f64,
    /// Where a page's `DevTools` open.
    pub devtools: Devtools,
    /// The colour theme of the dark appearance, by its id (`ayu-dark`).
    pub dark_theme: String,
    /// The colour theme of the light appearance, by its id (`ayu-light`).
    pub light_theme: String,
}

/// `settings_get`: the allowlisted settings.
#[derive(Debug)]
pub struct SettingsGet;

impl Operation for SettingsGet {
    const NAME: &'static str = "settings_get";
    const TITLE: &'static str = "Read settings";
    const SCOPE: Scope = Scope::Read;
    const DESCRIPTION: &'static str = "The settings an agent may read and change: appearance, the colour theme of the dark and of the light appearance, where the tabs and the address bar go, whether the unpinned pages are each space's or shared, worktree naming and folder, sidebar width, DevTools placement.";
    const HINTS: Hints = Hints::READ;
    type Input = NoInput;
    type Output = SettingsValues;

    fn summary(output: &SettingsValues) -> String {
        summary(output)
    }
}

/// The settings to change; absent fields stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsSetInput {
    /// `system`, `light` or `dark`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<Appearance>,
    /// Where every tab is: `top_rail` or `sidebar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Tabs>,
    /// Where the address bar is: `page` or `sidebar`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address_bar: Option<AddressBar>,
    /// Whose the unpinned pages are: each space's (`per_space`) or every space's (`shared`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loose_pages: Option<LoosePages>,
    /// Whether the sidebar is open when Koyo starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_open_on_launch: Option<bool>,
    /// Where new worktrees go, an absolute path; null for `~/koyo/workspaces`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[expect(
        clippy::option_option,
        reason = "left out keeps it, null resets it, a path sets it"
    )]
    pub worktrees_dir: Option<Option<String>>,
    /// What new branches are named under: `"githubUser"`, `"none"` or `{"custom": "…"}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_prefix: Option<BranchPrefix>,
    /// The sidebar's width, in points; kept within its limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f64>,
    /// Where a page's `DevTools` open, and the room they take.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devtools: Option<DevtoolsChange>,
    /// The colour theme of the dark appearance, by the id of a dark theme (`github-dark`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_theme: Option<String>,
    /// The colour theme of the light appearance, by the id of a light theme (`github-light`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_theme: Option<String>,
}

/// Reads a field that is present, null included, as `Some`; an absent one stays `None`
/// through `#[serde(default)]`. So `null` resets a setting and leaving it out keeps it.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// `settings_set`: change allowlisted settings.
#[derive(Debug)]
pub struct SettingsSet;

impl Operation for SettingsSet {
    const NAME: &'static str = "settings_set";
    const TITLE: &'static str = "Change settings";
    const SCOPE: Scope = Scope::Settings;
    const DESCRIPTION: &'static str = "Changes the settings settings_get reads; fields left out stay as they are, and null resets `worktreesDir`. Projects and the MCP server's own policy can't be changed here. Answers the settings after.";
    const HINTS: Hints = Hints::IDEMPOTENT;
    type Input = SettingsSetInput;
    type Output = SettingsValues;

    fn summary(output: &SettingsValues) -> String {
        format!("Settings saved: {}", summary(output))
    }
}

fn summary(output: &SettingsValues) -> String {
    let appearance = match output.appearance {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    format!(
        "{appearance} appearance, worktrees in {}",
        output
            .worktrees_dir
            .as_deref()
            .unwrap_or("~/koyo/workspaces")
    )
}
