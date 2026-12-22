//! The panes whose terminal ended or whose chat was deleted while the window was closed: they
//! leave their tabs, and what was opened or made meanwhile gets a tab of its own; a shell a
//! daemon's restart ended runs again in the pane it had.

use gpui_kit::TestAppContext;
use koyo_agent::ids::ThreadId;
use koyo_term_control::{Actor, ActorKind, Exit, Handle};

use super::{file, launched, main_with, page, split, tabs_of, titles, written};
use crate::model::SplitAxis;
use crate::shell::kept::shape::KeptTerminal;
use crate::shell::kept::{KeptPane, KeptTree};
use crate::test_support::scratch;
use crate::test_support::{repo, terminal_listed, terminals_listed};

fn kept_terminal(handle: &str) -> KeptTree {
    KeptTree::Pane(KeptPane::Terminal(KeptTerminal {
        handle: Handle(handle.into()),
    }))
}

#[gpui_kit::test]
fn a_terminal_that_ended_leaves_its_pane_and_one_opened_meanwhile_joins_the_group(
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
                kept_terminal("term_a"),
                example.clone(),
            ),
            split(
                SplitAxis::Row,
                0.5,
                example.clone(),
                kept_terminal("term_gone"),
            ),
            kept_terminal("term_gone_too"),
        ],
    );
    let path = file("kept-window-terminals-file", &kept);
    let (_, shell) = launched(&path, &[&root], cx);
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["Terminal", "Example"], &["Example", "Terminal"], &["Terminal"]]),
        "where they were, called what a terminal is until the daemon says"
    );

    terminals_listed(&shell, &root, &[("term_a", "zsh"), ("term_new", "build")], cx);
    cx.run_until_parked();
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["zsh", "Example"], &["Example"], &["Terminals"]]),
        "a split keeps its other side, and what's new joins the terminal group after"
    );
    let shows = cx.read(|cx| {
        let shell = shell.read(cx);
        let pane = (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .tabs()[0]
            .first();
        pane.drawn_terminal()
            .map(|terminal| terminal.handle.0.clone())
    });
    assert_eq!(shows, Some("term_a".to_owned()));
    let now = written(&path, cx);
    assert_eq!(
        now.projects[0].worktrees[0].tabs,
        [
            split(
                SplitAxis::Row,
                0.5,
                kept_terminal("term_a"),
                example.clone()
            ),
            example,
            KeptTree::Pane(KeptPane::TerminalGroup {
                terminals: vec![KeptTerminal {
                    handle: Handle("term_new".into()),
                }],
                shown: 0,
            }),
        ]
    );
}

/// A window kept by the builds before keeps each terminal's handle with what its tab was called
/// then, a name and where it came from, or a title, blank where the tab had none. Each comes back
/// called what a terminal is called until its daemon says, never blank, then what its daemon calls
/// it; and the file keeps it by its handle alone from then on.
#[gpui_kit::test]
fn a_terminal_kept_by_the_builds_before_comes_back_called_what_its_daemon_calls_it(
    cx: &mut TestAppContext,
) {
    let root = repo("kept-window-older-terminals", &[("README.md", "hi\n")]);
    let kept = main_with(&root, 0, &[kept_terminal("term_named"), kept_terminal("term_blank")]);
    let mut older = serde_json::to_value(&kept).unwrap();
    let tabs = &mut older["projects"][0]["worktrees"][0]["tabs"];
    tabs[0]["name"] = "zsh".into();
    tabs[0]["name_from"] = "program".into();
    tabs[1]["title"] = "".into();
    let path = scratch("kept-window-older-terminals-file").join("window.json");
    std::fs::write(&path, serde_json::to_vec(&older).unwrap()).unwrap();
    let (_, shell) = launched(&path, &[&root], cx);
    assert_eq!(
        tabs_of(&shell, &root, cx).0,
        titles(&[&["Terminal"], &["Terminal"]]),
        "none blank while the daemon hasn't said"
    );

    terminals_listed(&shell, &root, &[("term_named", "vim"), ("term_blank", "htop")], cx);
    cx.run_until_parked();
    assert_eq!(tabs_of(&shell, &root, cx).0, titles(&[&["vim"], &["htop"]]));
    shell.update(cx, |shell, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let at = shared.workspace.shown_tab(by).unwrap();
            shared.close_tab_now((at.0, at.1, 1), cx);
        });
    });
    let now = written(&path, cx);
    assert_eq!(now.projects[0].worktrees[0].tabs, [kept_terminal("term_named")]);
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let raw = raw["projects"][0]["worktrees"][0]["tabs"][0]
        .as_object()
        .unwrap()
        .clone();
    let keys: Vec<&String> = raw.keys().collect();
    assert_eq!(keys, ["kind", "handle"], "written again, what it was called isn't kept");
}

#[gpui_kit::test]
fn a_shell_a_daemon_restart_ended_runs_again_in_the_pane_it_had(cx: &mut TestAppContext) {
    let root = repo("kept-window-restart", &[("README.md", "hi\n")]);
    let example = page("https://example.com/", "Example");
    let beside = split(SplitAxis::Row, 0.5, kept_terminal("term_shell"), example);
    let path = file("kept-window-restart-file", &main_with(&root, 0, &[beside]));
    let (_, shell) = launched(&path, &[&root], cx);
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
            ended_ms: None,
        });
        let host = crate::place::HostId::This;
        shell.shared.update(cx, |shared, cx| {
            shared.take_terminals(host, std::slice::from_ref(&root), vec![ended], cx);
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
            .respawns(pane.drawn_terminal().unwrap())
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
    let (_, shell) = launched(&path, &[&root], cx);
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
