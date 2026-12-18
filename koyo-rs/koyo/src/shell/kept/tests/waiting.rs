//! What the file keeps of a project and its worktrees before their hosts list them: shown as
//! kept, a worktree its host no longer lists going with its tabs, and a project of a host not
//! heard from yet keeping its space and its tabs until the host lists its projects without it.

use gpui_kit::TestAppContext;

use super::{Kept, file, launched, main_with, page, project, worktree, written};
use crate::place::Key;
use crate::place::{HostId, Seat};
use crate::projects::read_worktrees;
use crate::test_support::{kept_window, open_page, repo, select, shell_with};

#[gpui_kit::test]
fn a_worktree_its_host_no_longer_lists_goes_with_its_tabs(cx: &mut TestAppContext) {
    let root = repo("kept-window-wait", &[("README.md", "hi\n")]);
    let gone = root.with_file_name("kept-window-wait-gone");
    let example = page("https://example.com/", "Example");
    let worktrees = vec![
        worktree(&root, true, 0, std::slice::from_ref(&example)),
        worktree(&gone, false, 0, &[page("https://example.org/", "Gone")]),
    ];
    let kept = Kept {
        projects: vec![project(&root, &gone, worktrees)],
        ..Kept::default()
    };
    let path = file("kept-window-wait-file", &kept);
    let (window, shell) = launched(&path, &[&root], cx);
    assert_eq!(
        written(&path, cx),
        main_with(&root, 0, std::slice::from_ref(&example)),
        "the worktree gone goes, its tabs too, and its project selects its main checkout"
    );
    select(&shell, &root, cx);
    open_page(window, &shell, Some("https://example.edu/"), cx);
    let now = written(&path, cx);
    assert_eq!(now.projects[0].worktrees[0].tabs.len(), 2);
}

/// Until this machine's host answers, a project the window kept keeps its space, its worktrees,
/// their tabs and the one selected: nothing of a host not heard from goes. Once the host lists
/// its projects without it, it goes.
#[gpui_kit::test]
fn a_host_not_heard_from_yet_keeps_its_projects_space_and_tabs(cx: &mut TestAppContext) {
    let root = repo("kept-unheard", &[("README.md", "hi\n")]);
    let other = repo("kept-unheard-other", &[("README.md", "hi\n")]);
    let tabs = [page("https://example.net/", "Other")];
    let waiting = project(&other, &other, vec![worktree(&other, true, 0, &tabs)]);
    let kept = Kept {
        projects: vec![waiting.clone()],
        ..Kept::default()
    };
    let path = file("kept-unheard-file", &kept);
    cx.executor().allow_parking();
    cx.update(crate::test_support::init);
    let unheard = Seat::here(&other).stand_in_key();
    cx.update(|cx| {
        crate::settings::update(cx, |settings| {
            let space = settings.add_space();
            settings.spaces[space].projects.push(unheard.clone());
        });
    });
    let (_, shell) = kept_window(&path, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.show_worktrees(&root, read_worktrees(&root), cx);
            shared.save_projects(cx);
        });
    });
    let now = written(&path, cx);
    assert!(now.projects.contains(&waiting), "it waits, with its worktree, tabs and selection");
    let space_of = |cx: &mut TestAppContext| cx.read(|cx| crate::settings::get(cx).space_of(&unheard));
    assert_eq!(space_of(cx), Some(1), "it keeps its space");

    let listed = vec![Seat::here(&root).stand_in_project()];
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.take_projects(HostId::This, listed, cx));
    });
    let heard = written(&path, cx);
    assert!(!heard.projects.contains(&waiting), "heard without it, it goes");
    assert_eq!(heard.projects.len(), 1);
    assert_eq!(space_of(cx), None, "and it leaves its space");
}

/// What the app knows of the projects is what the window holds: a project the window kept on a
/// host heard from already, as a window opened again finds it, is known until the host lists
/// its projects without it.
#[gpui_kit::test]
fn a_kept_project_is_known_while_the_window_holds_it(cx: &mut TestAppContext) {
    let root = repo("kept-known", &[("README.md", "hi\n")]);
    let other = repo("kept-known-other", &[("README.md", "hi\n")]);
    let (_, _first) = shell_with(&[&root], cx);
    let kept = Kept {
        projects: vec![
            project(&root, &root, vec![worktree(&root, true, 0, &[])]),
            project(&other, &other, vec![worktree(&other, true, 0, &[])]),
        ],
        ..Kept::default()
    };
    let path = file("kept-known-file", &kept);
    let (_, shell) = kept_window(&path, cx);
    let known = |cx: &mut TestAppContext| -> Vec<Key> {
        let known = cx.read(crate::workspace_service::known_projects);
        known.into_iter().map(|(key, _)| key).collect()
    };
    let (root_key, other_key) = (Seat::here(&root).stand_in_key(), Seat::here(&other).stand_in_key());
    assert!(known(cx).contains(&other_key), "the window holds it, so it's known");
    let listed = vec![Seat::here(&root).stand_in_project()];
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.take_projects(HostId::This, listed, cx));
    });
    assert_eq!(known(cx), [root_key], "heard without it, it's gone");
}
