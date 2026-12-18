//! A worktree moving between the hosts of a project (`docs/hosts.md` 3.2, 4.3): which copy the
//! window lists while two hosts list it, and its tabs and chats through the move.

use koyo_agent::ids::ThreadId;
use koyo_gateway_control::DeviceId;
use koyo_git::Head;
use koyo_workspace_control::{MoveState, Moving};

use crate::model::tests::workspace;
use crate::model::{PaneKind, Win, Workspace};
use crate::place::{HostId, Listed, Seat, WorktreeId};

const MEMBER: HostId = HostId::Member(DeviceId::from_bytes([1; 32]));

/// The project of `workspace` with `feat` too, held on the member as well, `feat` selected with a
/// chat tab of thread `t` on it: the workspace, and `feat`'s id.
fn feat_with_a_chat() -> (Workspace, WorktreeId) {
    let mut workspace = workspace(&["feat"]);
    let key = workspace.projects[0].key.clone();
    let there = Seat {
        host: MEMBER,
        path: "/srv/app".into(),
    };
    workspace.hold_project(&key, "app".into(), there);
    workspace.select_branch(Win::Main, 0, 1);
    let feat = workspace.projects[0].branches[1].id.clone();
    workspace.add_chat_tab(&Seat::here("/work/feat"), ThreadId("t".into()), "claude", true);
    (workspace, feat)
}

/// `feat` as `host` lists it at `path`, after `moves` moves, its move as `moving` says.
fn feat(id: &WorktreeId, path: &str, moves: u32, moving: Option<MoveState>) -> Listed {
    Listed {
        id: id.clone(),
        worktree: koyo_git::Worktree {
            path: path.into(),
            head: Head::Branch("feat".into()),
            is_main: false,
        },
        moves,
        moving: moving.map(|state| Moving {
            to: DeviceId::from_bytes([1; 32]),
            state,
        }),
        container: None,
    }
}

/// This machine's main checkout as it lists it, and `also`.
fn here(workspace: &Workspace, also: Option<Listed>) -> Vec<Listed> {
    let main = &workspace.projects[0].branches[0];
    let main = Listed::unmoved(main.id.clone(), main.worktree.clone());
    std::iter::once(main).chain(also).collect()
}

/// Where `feat` is, and how many tabs it has.
fn where_is(workspace: &Workspace, feat: &WorktreeId) -> Option<(HostId, usize)> {
    let (project, branch) = workspace.unit_of(feat)?;
    let unit = &workspace.projects[project].branches[branch];
    Some((unit.host, unit.tabs().len()))
}

#[test]
fn the_copy_that_moved_most_is_current_however_late_the_other_is_listed() {
    let (mut workspace, id) = feat_with_a_chat();
    let arrived = feat(&id, "/srv/work/feat", 1, None);
    workspace.set_worktrees((0, MEMBER), vec![arrived], &[]);
    assert_eq!(where_is(&workspace, &id), Some((MEMBER, 1)), "where it moved, with its tab");
    let left = feat(&id, "/work/feat", 0, Some(MoveState::Moving { environment: false }));
    let listed = here(&workspace, Some(left));
    workspace.set_worktrees((0, HostId::This), listed, &[]);
    assert_eq!(
        where_is(&workspace, &id),
        Some((MEMBER, 1)),
        "the copy left behind, listed later, moved less"
    );
    let selected = workspace.branch(Win::Main).map(|unit| unit.id.clone());
    assert_eq!(selected, Some(id), "still selected");
}

#[test]
fn a_worktree_under_way_stays_with_its_chats_until_the_host_it_went_to_lists_it() {
    let (mut workspace, id) = feat_with_a_chat();
    let under_way = feat(&id, "/work/feat", 0, Some(MoveState::Moving { environment: false }));
    let listed = here(&workspace, Some(under_way));
    workspace.set_worktrees((0, HostId::This), listed, &[]);
    workspace.close_chat_panes(HostId::This, &ThreadId("t".into()));
    assert_eq!(where_is(&workspace, &id), Some((HostId::This, 1)), "its host hands the chat on");
    let parked = here(&workspace, None);
    workspace.set_worktrees((0, HostId::This), parked, &[]);
    assert_eq!(where_is(&workspace, &id), Some((HostId::This, 1)), "parked, not gone");
    let arrived = feat(&id, "/srv/work/feat", 1, None);
    workspace.set_worktrees((0, MEMBER), vec![arrived], &[]);
    assert_eq!(where_is(&workspace, &id), Some((MEMBER, 1)), "there, with its tab");
    let (project, branch) = workspace.unit_of(&id).unwrap();
    let unit = &workspace.projects[project].branches[branch];
    assert_eq!(unit.tabs()[0].first().kind(), PaneKind::Chat);
}

#[test]
fn a_chat_its_host_removed_while_its_worktree_isnt_under_way_closes() {
    let (mut workspace, id) = feat_with_a_chat();
    let waiting = feat(&id, "/work/feat", 0, Some(MoveState::Waiting { chats: 1 }));
    let listed = here(&workspace, Some(waiting));
    workspace.set_worktrees((0, HostId::This), listed, &[]);
    workspace.close_chat_panes(HostId::This, &ThreadId("t".into()));
    assert_eq!(where_is(&workspace, &id), Some((HostId::This, 0)));
}
