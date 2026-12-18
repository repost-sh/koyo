//! A server removed from the pool, whose worktree the window kept: shown as the window last knew
//! it while the gateway shows no pool, as before it first does, or one that still has it, and gone
//! with the server, from the window and its file, once the gateway shows the pool without it,
//! with remote access off as on.

use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::TestAppContext;
use koyo_gateway_control::DeviceId;
use koyo_workspace_control::Head;

use super::{Kept, KeptProject, KeptWorktree, file, launched, main_with, project, worktree, written};
use crate::hosts::{self, Pool};
use crate::place::{HostId, Seat, WorktreeId};
use crate::test_support::repo;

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
        held: Vec::new(),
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
        shell.read_with(cx, |shell, cx| {
            let project = &shell.shared.read(cx).workspace.projects[0];
            let part = project.part(&removed).map(|part| part.seat.path.clone());
            let units = project.branches.iter().filter(|unit| unit.host == removed);
            (part, units.count())
        })
    };
    assert_eq!(on_removed(cx), as_kept, "as kept, before the pool shows");

    let shown = |pool: Option<Pool>, cx: &mut TestAppContext| {
        cx.update(|cx| hosts::follow_pool(cx, pool));
        cx.run_until_parked();
        on_removed(cx)
    };
    assert_eq!(shown(None, cx), as_kept, "as kept, with no pool shown");
    let off = |keys: &[DeviceId]| Some(Pool::Off(keys.iter().copied().collect::<BTreeSet<_>>()));
    let still = shown(off(&[REMOVED]), cx);
    assert_eq!(still, as_kept, "as kept, while the pool has it, remote access off");
    let gone = shown(off(&[]), cx);
    assert_eq!(gone, (None, 0), "gone once the pool shows it isn't in it, remote access off");
    assert_eq!(written(&path, cx), main_with(&root, 0, &[]), "and gone from the file");
}
