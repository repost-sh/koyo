//! The window coming back as the file has it: splits, order across kinds, the tab shown and
//! the checkout selected; nothing made until it's shown (the panes whose terminal ended or whose
//! chat was deleted while the window was closed are `gone.rs`'s).

use std::path::Path;

use gpui_kit::{AppContext as _, TestAppContext};

use super::{
    at, checkout, file, launch, main_with, page, read_file, split, tabs_of, titles, written,
};
use crate::editor::{Place, Show};
use crate::model::Win;
use crate::model::{Content, SplitAxis, Tab, ViewerFile};
use crate::shell::kept::{Kept, KeptPane, KeptProject, KeptTree};
use crate::test_support::{draw, git, open_page, repo, select, shell_with};

#[gpui_kit::test]
fn the_window_comes_back_split_ordered_and_selected_as_it_was(cx: &mut TestAppContext) {
    let root = repo("kept-window-back", &[("shot.png", "not drawn\n")]);
    let feature = root.with_file_name(format!("kept-window-back-feature-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&feature);
    let folder = feature.to_str().unwrap();
    git(&root, &["worktree", "add", "-q", "-b", "feature", folder]);
    let feature = std::fs::canonicalize(&feature).unwrap();
    let kept = split_and_ordered(&root, &feature);
    let path = file("kept-window-back-file", &kept);
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);

    let selected = cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        workspace
            .branch(Win::Main)
            .expect("a checkout")
            .worktree
            .path
            .clone()
    });
    assert_eq!(selected, feature, "on the worktree it was on");
    assert_eq!(
        tabs_of(&shell, &root, cx),
        (titles(&[&["Example"], &["New chat", "App"]]), 1)
    );
    assert_eq!(
        tabs_of(&shell, &feature, cx),
        (titles(&[&["New chat"], &["shot.png"], &["Editor"]]), 1)
    );
    cx.read(|cx| {
        let workspace = &shell.read(cx).shared.read(cx).workspace;
        let main = &workspace.projects[0].branches[workspace.unit_at(&root).unwrap().1];
        let Tab::Split(split) = &main.tabs()[1] else {
            panic!("split as it was");
        };
        assert_eq!(split.axis, SplitAxis::Column);
        assert!((split.ratio - 0.3).abs() < f32::EPSILON);
        let made = (main.tabs().iter().flat_map(Tab::panes)).any(|pane| pane.view().is_some());
        assert!(!made, "no page is made until its tab is shown");
    });

    draw(window, cx);
    let opened = |tab: usize, cx: &TestAppContext| {
        cx.read(|cx| {
            let workspace = &shell.read(cx).shared.read(cx).workspace;
            let pane = workspace.branch(Win::Main).expect("a checkout").tabs()[tab].first();
            (
                pane.viewer().is_some(),
                pane.editor().is_some(),
                matches!(
                    pane.content,
                    Content::Viewer(ViewerFile::Unopened(_)) | Content::Editor(None)
                ),
            )
        })
    };
    assert_eq!(opened(1, cx), (true, false, false), "the picture it showed");
    assert_eq!(opened(2, cx), (false, false, true), "not shown, not made");
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let (project, branch, _) = shared.workspace.shown_tab(by).unwrap();
            shared.workspace.select_tab(by, project, branch, 2);
            cx.notify();
        });
    });
    draw(window, cx);
    assert_eq!(opened(2, cx), (false, true, false), "the checkout's Editor");

    let mut expected = kept;
    expected.checkouts[1].tabs.pop();
    expected.checkouts[1].shown = 2;
    assert_eq!(written(&path, cx), expected);
}

/// The file of a window on `feature`, a worktree of the project at `root`: the main checkout's
/// tabs a page then a split, the worktree's a chat, a picture, the Editor and a picture that's
/// gone.
fn split_and_ordered(root: &Path, feature: &Path) -> Kept {
    Kept {
        projects: vec![KeptProject {
            project: root.to_owned(),
            checkout: feature.to_owned(),
        }],
        checkouts: vec![
            checkout(
                root,
                root,
                1,
                &[
                    page("https://example.com/", "Example"),
                    split(
                        SplitAxis::Column,
                        0.3,
                        KeptTree::Pane(KeptPane::NewChat),
                        page("http://localhost:3000/", "App"),
                    ),
                ],
            ),
            checkout(
                root,
                feature,
                1,
                &[
                    KeptTree::Pane(KeptPane::NewChat),
                    KeptTree::Pane(KeptPane::Viewer {
                        path: feature.join("shot.png"),
                    }),
                    KeptTree::Pane(KeptPane::Editor),
                    KeptTree::Pane(KeptPane::Viewer {
                        path: feature.join("gone.png"),
                    }),
                ],
            ),
        ],
        ..Kept::default()
    }
}

#[gpui_kit::test]
fn a_picture_or_the_editor_brought_back_is_found_rather_than_opened_again(
    cx: &mut TestAppContext,
) {
    let root = repo(
        "kept-window-again",
        &[("README.md", "hi\n"), ("shot.png", "not drawn\n")],
    );
    let kept = main_with(
        &root,
        0,
        &[
            KeptTree::Pane(KeptPane::NewChat),
            KeptTree::Pane(KeptPane::Viewer {
                path: root.join("shot.png"),
            }),
            KeptTree::Pane(KeptPane::Editor),
        ],
    );
    let path = file("kept-window-again-file", &kept);
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    draw(window, cx);
    let before = titles(&[&["New chat"], &["shot.png"], &["Editor"]]);
    assert_eq!(tabs_of(&shell, &root, cx), (before.clone(), 0));

    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_file(Place::file("shot.png"), true, window, cx);
        });
    })
    .unwrap();
    draw(window, cx);
    assert_eq!(tabs_of(&shell, &root, cx), (before.clone(), 1));
    let opened = cx.read(|cx| {
        let pane = (shell.read(cx).shared.read(cx).workspace)
            .tab_shown(Win::Main)
            .map(Tab::first);
        pane.is_some_and(|pane| pane.viewer().is_some())
    });
    assert!(opened, "the picture it was brought back for");

    cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.edit(Show::Changes, true, window, cx));
    })
    .unwrap();
    draw(window, cx);
    assert_eq!(tabs_of(&shell, &root, cx), (before, 2));
    let asked = cx.read(|cx| {
        let pane = (shell.read(cx).shared.read(cx).workspace)
            .tab_shown(Win::Main)
            .map(Tab::first)?;
        Some(pane.editor()?.read(cx).asked().to_vec())
    });
    assert_eq!(
        asked,
        Some(vec![Show::Changes]),
        "the checkout's Editor, the one brought back"
    );
}

#[gpui_kit::test]
fn a_page_brought_back_opens_only_once_shown_and_reopens_at_its_address(cx: &mut TestAppContext) {
    let root = repo("kept-window-lazy", &[("README.md", "hi\n")]);
    let chat = KeptTree::Pane(KeptPane::NewChat);
    let kept = main_with(
        &root,
        0,
        &[chat.clone(), page("https://example.com/", "Example")],
    );
    let path = file("kept-window-lazy-file", &kept);
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    draw(window, cx);
    let page_pane = cx.read(|cx| {
        (shell.read(cx).shared.read(cx).workspace)
            .branch(Win::Main)
            .unwrap()
            .tabs()[1]
            .first()
            .id
    });
    let view = |cx: &TestAppContext| {
        cx.read(|cx| {
            let unit = (shell.read(cx).shared.read(cx).workspace)
                .branch(Win::Main)
                .unwrap();
            unit.pane(page_pane).and_then(|pane| pane.view().cloned())
        })
    };
    assert!(view(cx).is_none(), "not shown, no page");

    let page_at = at(&shell, page_pane, cx);
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.close_tab_now(page_at, cx));
    });
    assert_eq!(written(&path, cx), main_with(&root, 0, &[chat]));
    let reopened = cx.update_window(window, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.reopen_closed_tab(window, cx))
    });
    let (project, branch, at) = page_at;
    let back = Some(crate::model::Spot::Checkout(project, branch, at));
    assert_eq!(reopened.unwrap(), back, "back where it was");
    draw(window, cx);
    let page = view(cx).expect("shown, its page is made");
    cx.read(|cx| {
        assert_eq!(page.read(cx).address(), "https://example.com/");
        assert!(!page.read(cx).is_start_page());
    });
    assert_eq!(
        read_file(&path).checkouts[0].tabs.len(),
        1,
        "not written yet"
    );
    let back = main_with(&root, 1, &kept.checkouts[0].tabs);
    assert_eq!(written(&path, cx), back, "kept again, and shown");
}

/// As the red button and the Dock do it: the window goes, its shell with it, and a new window
/// with a new shell opens while the app runs on (`main.rs`, `open_main_window`).
#[gpui_kit::test]
fn a_window_closed_and_opened_again_comes_back_as_it_was(cx: &mut TestAppContext) {
    let root = repo("kept-window-reopen", &[("README.md", "hi\n")]);
    let path = file("kept-window-reopen-file", &Kept::default());
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    let example = open_page(window, &shell, Some("https://example.com/"), cx);
    shell.update(cx, |shell, cx| {
        shell.new_tab(crate::model::NewPane::Chat, cx);
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let unit = shared.workspace.branch_mut(by).unwrap();
            assert!(unit.drop_tab(by, 1, example, crate::model::Edge::Right));
            unit.tabs_mut()[0].split_at_mut(&[]).unwrap().ratio = 0.25;
            cx.notify();
        });
    });
    open_page(window, &shell, Some("https://example.org/"), cx);
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.select_tab(by, 0, 0, 0);
            cx.notify();
        });
    });
    cx.run_until_parked();
    let before = tabs_of(&shell, &root, cx);
    assert_eq!(
        before,
        (titles(&[&["example.com", "New chat"], &["example.org"]]), 0)
    );

    assert!(!path.exists());
    drop(shell);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        read_file(&path).checkouts.len(),
        1,
        "written on the way out"
    );

    let (_, shell) = crate::test_support::in_window(
        gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(900.)),
        cx,
        |window, cx| {
            let kept = crate::shell::KeptWindow::default();
            let shared = cx.new(|cx| crate::shell::Shared::new(kept, cx));
            cx.new(|cx| crate::shell::Shell::new(window, shared, Win::Main, cx))
        },
    );
    shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, _| shared.workspace.add_project(root.clone()));
    });
    launch(&shell, &path, &[&root], cx);
    assert_eq!(tabs_of(&shell, &root, cx), before);
    cx.read(|cx| {
        let unit = &shell.read(cx).shared.read(cx).workspace.projects[0].branches[0];
        let Tab::Split(split) = &unit.tabs()[0] else {
            panic!("split as it was");
        };
        assert_eq!(split.axis, SplitAxis::Row);
        assert!((split.ratio - 0.25).abs() < f32::EPSILON);
        assert!(
            split.second.first().chat().is_none(),
            "the unsent chat, its tab kept"
        );
    });
}

/// A window opened again while the app runs, as the Dock opens one, brings back what its file
/// holds, read as a launch reads it once the writes due as the last one closed have landed
/// (`shell::reopen`).
#[gpui_kit::test]
fn a_window_opened_again_brings_back_what_its_file_holds(cx: &mut TestAppContext) {
    let root = repo("kept-window-reopened", &[("README.md", "hi\n")]);
    let path = file("kept-window-reopened-file", &Kept::default());
    let (window, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    select(&shell, &root, cx);
    open_page(window, &shell, Some("https://example.com/"), cx);
    cx.run_until_parked();
    drop(shell);
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let edited = main_with(&root, 0, &[page("https://example.org/", "example.org")]);
    std::fs::write(&path, crate::kept_file::encode(&edited).unwrap()).unwrap();

    let opened = std::rc::Rc::new(std::cell::RefCell::new(None));
    cx.update(|cx| {
        let slot = opened.clone();
        let open = move |kept, cx: &mut gpui_kit::App| {
            let options = crate::window_options::base();
            let (_, shell) = gpui_kit::open_window(options, cx, |window, cx| {
                let shared = cx.new(|cx| crate::shell::Shared::new(kept, cx));
                cx.new(|cx| crate::shell::Shell::new(window, shared, Win::Main, cx))
            })?;
            slot.replace(Some(shell));
            Ok(())
        };
        crate::shell::reopen(Some(path.clone()), open, |_, _| {}, cx);
    });
    cx.run_until_parked();
    let shell = opened.take().expect("the window opened once its file was read");
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.add_project(root.clone());
            shared.show_worktrees(&root, crate::projects::read_worktrees(&root), cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(tabs_of(&shell, &root, cx), (titles(&[&["example.org"]]), 0));
}
