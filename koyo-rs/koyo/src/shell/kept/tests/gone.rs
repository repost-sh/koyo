//! The panes whose terminal ended or whose chat was deleted while the window was closed: they
//! leave their tabs, and what was opened or made meanwhile gets a tab of its own; a shell a
//! daemon's restart ended runs again in the pane it had.

use gpui_kit::TestAppContext;
use koyo_agent::protocol::ids::ThreadId;
use koyo_term_control::{Actor, ActorKind, Exit, Handle};

use super::{file, launch, main_with, page, split, tabs_of, titles, written};
use crate::model::SplitAxis;
use crate::shell::kept::{KeptPane, KeptTree};
use crate::test_support::{repo, shell_with, terminal_listed, terminals_listed};

fn kept_terminal(handle: &str, name: &str) -> KeptTree {
    KeptTree::Pane(KeptPane::Terminal {
        handle: Handle(handle.into()),
        name: name.into(),
    })
}

#[gpui_kit::test]
fn a_terminal_that_ended_leaves_its_pane_and_one_opened_meanwhile_gets_a_tab(
    cx: &mut TestAppContext,
) {
    let root = repo("kept-window-terminals", &[("README.md", "hi\n")]);
    let example = page("https://example.com/", "Example");
    let kept = main_with(
        &root,
        0,
        &[
            split(
                SplitAxis::Row,
                0.5,
                kept_terminal("term_a", "zsh"),
                example.clone(),
            ),
            split(
                SplitAxis::Row,
                0.5,
                example.clone(),
                kept_terminal("term_gone", "dev"),
            ),
            kept_terminal("term_gone_too", "tests"),
        ],
    );
    let path = file("kept-window-terminals-file", &kept);
    let (_, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["zsh", "Example"], &["Example", "dev"], &["tests"]]),
        "where they were, until the daemon says"
    );

    terminals_listed(
        &shell,
        &root,
        &[("term_a", "zsh"), ("term_new", "build")],
        cx,
    );
    cx.run_until_parked();
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["zsh", "Example"], &["Example"], &["build"]]),
        "a split keeps its other side, and what's new comes after"
    );
    let shows = cx.read(|cx| {
        let shell = shell.read(cx);
        let pane = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs()[0]
            .first();
        let kept = (shell.shared.read(cx))
            .terminals
            .kept(pane.terminal().unwrap());
        kept.map(|(handle, name)| (handle.0.clone(), name.to_owned()))
    });
    assert_eq!(shows, Some(("term_a".to_owned(), "zsh".to_owned())));
    let now = written(&path, cx);
    assert_eq!(
        now.checkouts[0].tabs,
        [
            split(
                SplitAxis::Row,
                0.5,
                kept_terminal("term_a", "zsh"),
                example.clone()
            ),
            example,
            kept_terminal("term_new", "build"),
        ]
    );
}

#[gpui_kit::test]
fn a_shell_a_daemon_restart_ended_runs_again_in_the_pane_it_had(cx: &mut TestAppContext) {
    let root = repo("kept-window-restart", &[("README.md", "hi\n")]);
    let example = page("https://example.com/", "Example");
    let beside = split(
        SplitAxis::Row,
        0.5,
        kept_terminal("term_shell", "zsh"),
        example,
    );
    let path = file("kept-window-restart-file", &main_with(&root, 0, &[beside]));
    let (_, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    shell.update(cx, |shell, cx| {
        let mut ended = terminal_listed("term_shell", "zsh", &root);
        ended.record.created_by = Actor {
            kind: ActorKind::Human,
            id: "app".into(),
            label: "you".into(),
        };
        ended.record.exit = Some(Exit {
            code: None,
            signal: None,
            daemon_restart: true,
        });
        shell.shared.update(cx, |shared, cx| {
            shared.take_terminals(std::slice::from_ref(&root), vec![ended], cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["zsh", "Example"]]),
        "in the split it was in"
    );
    let runs_again = cx.read(|cx| {
        let shell = shell.read(cx);
        let pane = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs()[0]
            .first();
        (shell.shared.read(cx))
            .terminals
            .kept(pane.terminal().unwrap())
            .is_none()
    });
    assert!(runs_again, "a shell run again, not the one that ended");
}

#[gpui_kit::test]
fn a_chat_deleted_leaves_its_pane_and_one_made_meanwhile_gets_a_tab(cx: &mut TestAppContext) {
    let root = repo("kept-window-chats", &[("README.md", "hi\n")]);
    let chat = |thread: &str, title: &str| {
        KeptTree::Pane(KeptPane::Chat {
            thread: ThreadId(thread.into()),
            title: title.into(),
            provider: None,
        })
    };
    let new_chat = KeptTree::Pane(KeptPane::NewChat);
    let kept = main_with(
        &root,
        1,
        &[
            split(SplitAxis::Row, 0.5, chat("0002", "Deleted"), new_chat),
            chat("0001", "Plan"),
        ],
    );
    let path = file("kept-window-chats-file", &kept);
    let (_, shell) = shell_with(&[&root], cx);
    launch(&shell, &path, &[&root], cx);
    assert_eq!(
        tabs_of(&shell, &root, cx),
        (titles(&[&["Deleted", "New chat"], &["Plan"]]), 1),
        "titled as they were, until the host says"
    );

    let summary = |id: &str, title: &str| crate::chat::tests::summary(id, &root, title, true);
    let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chats().clone());
    chats.update(cx, |chats, cx| {
        chats.hear_list(
            vec![summary("0001", "The plan"), summary("0003", "Made since")],
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        tabs_of(&shell, &root, cx),
        (titles(&[&["New chat"], &["The plan"], &["Made since"]]), 1),
        "the unsent chat keeps its tab; the tab shown stays shown"
    );
}
