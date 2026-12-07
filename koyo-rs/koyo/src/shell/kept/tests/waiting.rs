//! What waits in the file for a checkout the window doesn't list yet: for its project's
//! listing, and for its host's answer, which nothing of a host not heard from goes before.

use gpui_kit::TestAppContext;

use super::{Kept, checkout, file, launch, page, selected, tabs_of, titles, written};
use crate::place::{HostId, WorktreeId};
use crate::projects::read_worktrees;
use crate::shell::Shell;
use crate::test_support::{open_page, repo, select, shell_with};

#[gpui_kit::test]
fn tabs_wait_for_their_checkout_and_go_with_it_or_its_project(cx: &mut TestAppContext) {
    let root = repo("kept-window-wait", &[("README.md", "hi\n")]);
    let later = repo("kept-window-wait-later", &[("README.md", "hi\n")]);
    let gone = root.with_file_name("kept-window-wait-gone");
    let example = page("https://example.com/", "Example");
    let waiting = checkout(&later, &later, 0, &[page("https://example.net/", "Later")]);
    let kept = Kept {
        projects: vec![selected(&later, &later)],
        checkouts: vec![
            checkout(&root, &root, 0, std::slice::from_ref(&example)),
            checkout(&root, &gone, 0, &[page("https://example.org/", "Gone")]),
            waiting.clone(),
        ],
        ..Kept::default()
    };
    let path = file("kept-window-wait-file", &kept);
    let (window, shell) = shell_with(&[&root], cx);
    shell.update(cx, |shell, _| {
        shell.workspace.add_project(WorktreeId::here(&later));
    });
    select(&shell, &root, cx);
    launch(&shell, &path, &[&root], cx);
    let now = written(&path, cx);
    assert_eq!(
        now.checkouts,
        [checkout(&root, &root, 0, &[example]), waiting.clone()],
        "a checkout its project lists no more goes; one not listed yet waits"
    );
    assert!(
        now.projects.contains(&kept.projects[0]),
        "and so does what its project had selected"
    );

    open_page(window, &shell, Some("https://example.edu/"), cx);
    let carried = written(&path, cx);
    assert_eq!(carried.checkouts.last(), Some(&waiting));
    assert_eq!(carried.checkouts[0].tabs.len(), 2);

    shell.update(cx, |shell, cx| {
        shell.show_worktrees(&later, read_worktrees(&later), cx);
    });
    cx.run_until_parked();
    assert_eq!(tabs_of(&shell, &later, cx), (titles(&[&["Later"]]), 0));
    let listed = vec![WorktreeId::here(&root)];
    shell.update(cx, |shell, cx| shell.take_projects(HostId::This, listed, cx));
    let left = written(&path, cx);
    assert_eq!(left.checkouts.len(), 1);
    assert_eq!(left.checkouts[0].checkout, root);
    assert_eq!(left.projects.len(), 1);
}

/// Until this machine's host answers, a project the window doesn't list yet keeps its space,
/// and its tabs and its selected checkout wait in the file: nothing of a host not heard from goes.
/// Once the host lists its projects without it, they go.
#[gpui_kit::test]
fn a_host_not_heard_from_yet_keeps_its_projects_space_and_tabs(cx: &mut TestAppContext) {
    let root = repo("kept-unheard", &[("README.md", "hi\n")]);
    let other = repo("kept-unheard-other", &[("README.md", "hi\n")]);
    let waiting = checkout(&other, &other, 0, &[page("https://example.net/", "Other")]);
    let kept = Kept {
        projects: vec![selected(&other, &other)],
        checkouts: vec![waiting.clone()],
        ..Kept::default()
    };
    let path = file("kept-unheard-file", &kept);
    cx.executor().allow_parking();
    cx.update(crate::test_support::init);
    let (_, shell) = crate::test_support::shell_window(cx);
    shell.update(cx, |shell, cx| {
        shell.workspace.add_project(WorktreeId::here(&root));
        shell.show_worktrees(&root, read_worktrees(&root), cx);
    });
    let unheard = WorktreeId::here(&other);
    cx.update(|cx| {
        crate::settings::update(cx, |settings| {
            let space = settings.add_space();
            settings.spaces[space].projects.push(unheard.clone());
        });
    });
    launch(&shell, &path, &[&root], cx);
    shell.update(cx, Shell::save_projects);
    let now = written(&path, cx);
    assert!(now.checkouts.contains(&waiting), "its tabs wait");
    assert!(now.projects.contains(&kept.projects[0]), "and its selected checkout");
    let space_of = |cx: &mut TestAppContext| cx.read(|cx| crate::settings::get(cx).space_of(&unheard));
    assert_eq!(space_of(cx), Some(1), "it keeps its space");

    let listed = vec![WorktreeId::here(&root)];
    shell.update(cx, |shell, cx| shell.take_projects(HostId::This, listed, cx));
    let heard = written(&path, cx);
    assert!(!heard.checkouts.contains(&waiting), "heard without it, its tabs go");
    assert!(!heard.projects.contains(&kept.projects[0]));
    assert_eq!(space_of(cx), None, "and it leaves its space");
}
