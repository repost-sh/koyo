//! What the Mac's app of the phone's tests (`mac.rs`) says besides its layout: its settings,
//! new branches under `me` and the themes it draws in, and the projects and spaces it lists
//! once it's told to (`MacApp::lists`).

use std::path::Path;

use koyo_app_api::ops::project::{ProjectListOutput, SpaceInfo};
use koyo_app_api::ops::settings::{
    AddressBar, Appearance, BranchPrefix, Devtools, DevtoolsDock, LoosePages, SettingsValues, Tabs,
};
use koyo_app_api::ops::shared::{Head, ProjectInfo, ProjectKey, WorktreeInfo};
use koyo_workspace_control::{Key, WorktreeId};

use crate::look::Themes;

/// The Mac's settings: new branches under `me`.
pub fn settings(themes: &Themes) -> SettingsValues {
    SettingsValues {
        appearance: Appearance::System,
        tabs: Tabs::TopRail,
        address_bar: AddressBar::Page,
        loose_pages: LoosePages::PerSpace,
        sidebar_open_on_launch: true,
        worktrees_dir: None,
        branch_prefix: BranchPrefix::Custom("me".to_owned()),
        sidebar_width: 260.0,
        devtools: Devtools {
            dock: DevtoolsDock::Bottom,
            height: 300.0,
            width: 400.0,
        },
        dark_theme: themes.dark.clone(),
        light_theme: themes.light.clone(),
    }
}

/// What the Mac lists (`MacApp::lists`): `project`, known by `key`, with its main checkout `worktree`,
/// in the first of two spaces, the one shown; the second has none.
pub fn sidebar(project: &Path, worktree: &WorktreeId, key: &Key) -> ProjectListOutput {
    let key = match key.clone() {
        Key::Remote { remote } => ProjectKey::Remote { remote },
        Key::Minted { id } => ProjectKey::Minted { id },
    };
    let space = |id, name: &str, projects| SpaceInfo {
        id,
        name: name.to_owned(),
        projects,
    };
    ProjectListOutput {
        projects: vec![ProjectInfo {
            path: project.display().to_string(),
            name: "koyo".to_owned(),
            selected: true,
            error: None,
            worktrees: vec![WorktreeInfo {
                id: worktree.0.clone(),
                path: project.display().to_string(),
                head: Head::Branch("main".to_owned()),
                main: true,
                selected: true,
                tabs: 2,
                terminals: 2,
            }],
            key: key.clone(),
        }],
        spaces: vec![space(1, "Work", vec![key]), space(2, "Side", Vec::new())],
        shown_space: 1,
    }
}
