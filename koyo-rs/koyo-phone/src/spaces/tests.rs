use koyo_app_api::ops::project::{ProjectListOutput, SpaceInfo};
use koyo_app_api::ops::shared::{Head, ProjectInfo, ProjectKey, WorktreeInfo};
use koyo_workspace_api::{Key, WorktreeId};

use koyo_pool_api::DeviceId;

use super::{Placed, Sidebar, Space, near};
use crate::answered::Answered;

/// The project with the remote `remote`, listed with the worktrees `ids`, in that order.
fn project(remote: &str, ids: &[&str]) -> ProjectInfo {
    ProjectInfo {
        path: format!("/code/{remote}"),
        name: remote.to_owned(),
        selected: false,
        error: None,
        worktrees: (ids.iter())
            .map(|id| WorktreeInfo {
                id: (*id).to_owned(),
                path: format!("/code/{remote}/{id}"),
                head: Head::Branch((*id).to_owned()),
                main: false,
                selected: false,
                tabs: 0,
                terminals: 0,
            })
            .collect(),
        key: ProjectKey::Remote {
            remote: remote.to_owned(),
        },
    }
}

fn space(id: u64, remotes: &[&str]) -> SpaceInfo {
    SpaceInfo {
        id,
        name: format!("Space {id}"),
        projects: (remotes.iter())
            .map(|remote| ProjectKey::Remote {
                remote: (*remote).to_owned(),
            })
            .collect(),
    }
}

fn placed(remote: &str, ids: &[&str]) -> Placed {
    Placed {
        key: Key::Remote {
            remote: remote.to_owned(),
        },
        worktrees: ids.iter().map(|id| WorktreeId((*id).to_owned())).collect(),
    }
}

#[test]
fn each_space_lists_its_projects_in_its_order_with_their_worktrees_in_the_sidebars() {
    let listed = ProjectListOutput {
        projects: vec![
            project("a", &["a1", "a2"]),
            project("b", &["b2", "b1"]),
            project("c", &[]),
        ],
        spaces: vec![space(3, &["b", "gone", "a"]), space(1, &["c"])],
        shown_space: 1,
    };
    let sidebar = Sidebar::from(listed);
    assert_eq!(sidebar.shown, 1);
    assert_eq!(
        sidebar.spaces,
        vec![
            Space {
                id: 3,
                name: "Space 3".to_owned(),
                projects: vec![placed("b", &["b2", "b1"]), placed("a", &["a1", "a2"])],
            },
            Space {
                id: 1,
                name: "Space 1".to_owned(),
                projects: vec![placed("c", &[])],
            },
        ]
    );
}

#[test]
fn the_home_is_listed_in_the_picked_macs_spaces_else_the_first_mac_that_has_any() {
    let macs = [1, 2, 3].map(|byte| DeviceId::from_bytes([byte; 32]));
    let sidebar = |spaces: Vec<Space>| Sidebar { spaces, shown: 1 };
    let work = |name: &str| Space {
        id: 1,
        name: name.to_owned(),
        projects: Vec::new(),
    };
    let mut sidebars = Answered::default();
    sidebars.set(macs[0], sidebar(Vec::new()));
    sidebars.set(macs[1], sidebar(vec![work("Second")]));
    sidebars.set(macs[2], sidebar(vec![work("Third")]));
    let named =
        |picked| near(&sidebars, picked).map(|listed: &Sidebar| listed.spaces[0].name.as_str());
    assert_eq!(named(None), Some("Second"), "the first Mac lists no space");
    assert_eq!(named(Some(macs[2])), Some("Third"));
    assert_eq!(named(Some(macs[0])), Some("Second"), "the Mac picked lists no space");
    assert_eq!(near(&Answered::default(), None), None);
}
