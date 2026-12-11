//! A server removed from the pool, whose worktree the window kept: shown as the window last knew
//! it while the gateway shows no pool, as before it first does or with remote access off, and
//! gone with the server, from the window and its file, once the gateway shows the pool without
//! it.

use std::path::PathBuf;

use gpui_kit::TestAppContext;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Head;

use super::{Kept, KeptProject, KeptWorktree, file, launched, main_with, project, worktree, written};
use crate::hosts;
use crate::place::{HostId, Seat, WorktreeId};
use crate::test_support::repo;

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const REMOVED: DeviceId = DeviceId::from_bytes([7; 32]);

#[gpui_kit::test]
fn a_removed_servers_worktree_goes_once_the_pool_shows_it_gone(cx: &mut TestAppContext) {
    let root = repo("kept-removed-shop", &[("README.md", "hi\n")]);
    let removed = HostId::Member(REMOVED);
    let there = Seat {
        host: removed,
        path: PathBuf::from("/var/lib/koyo/projects/shop"),
    };
    let environment = KeptWorktree {
        id: WorktreeId("shop-environment".into()),
        seat: Seat {
            host: removed,
            path: PathBuf::from("/var/lib/koyo/work/shop-environment"),
        },
        head: Head::Branch("koyo/environment".into()),
        main: false,
        shown: 0,
        collapsed: false,
        tabs: Vec::new(),
    };
    let as_kept = (Some(there.path.clone()), 1);
    let held = project(&root, &root, vec![worktree(&root, true, 0, &[]), environment]);
    let kept = Kept {
        projects: vec![KeptProject {
            hosts: vec![Seat::here(&root), there],
            ..held
        }],
        ..Kept::default()
    };
    let path = file("kept-removed-file", &kept);
    let (_, shell) = launched(&path, &[&root], cx);
    let on_removed = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| {
            let project = &shell.workspace.projects[0];
            let part = project.part(&removed).map(|part| part.seat.path.clone());
            let units = project.branches.iter().filter(|unit| unit.host == removed);
            (part, units.count())
        })
    };
    assert_eq!(on_removed(cx), as_kept, "as kept, before the pool shows");

    cx.update(|cx| hosts::follow_pool(cx, None, Vec::new()));
    cx.run_until_parked();
    assert_eq!(on_removed(cx), as_kept, "as kept, with no pool shown");

    cx.update(|cx| hosts::follow_pool(cx, Some((THIS, "Mac".to_owned())), Vec::new()));
    cx.run_until_parked();
    assert_eq!(on_removed(cx), (None, 0), "gone once the pool shows it isn't in it");
    assert_eq!(written(&path, cx), main_with(&root, 0, &[]), "and gone from the file");
}
