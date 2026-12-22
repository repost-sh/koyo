use std::process::Command;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use koyo_agent::activity::Attention;
use koyo_agent::own::OwnHost;
use koyo_agent::cli::{CliChatState, CliChatSummary};
use koyo_agent::ids::CliChatId;
use koyo_agent::model::Beside;
use koyo_daemon::DaemonDir;
use koyo_term_control::{
    CliChat, Event, EventKind, Exit, Handle, Program, Status, TerminalRecord, TerminalSummary,
};
use koyo_agent::harness;

use super::FirstMessage;
use crate::cli_chat;
use crate::model::{NewPane, PaneKind};
use crate::place::HostId;
use crate::settings::{self, Harness};
use crate::shell::Shell;
use crate::terminals::watch::Listed;
use crate::test_support::{close_shown, repo, select, shell_with, term, terminal_record};

/// A window on one checkout with a new chat in Claude's own CLI shown, its terminal not open
/// yet: the chat.
fn chatting(name: &str, cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Shell>, CliChat) {
    let root = repo(name, &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    cx.update(|cx| {
        let claude = harness::Harness::Claude;
        settings::update(cx, |settings| {
            settings.chat_cli_mut(claude).runs_in = Harness::Cli;
        });
    });
    shell.update(cx, |shell, cx| shell.new_tab(NewPane::Chat, cx));
    cx.run_until_parked();
    let chat = shell.read_with(cx, |shell, cx| {
        let pane = (shell.shared.read(cx).workspace)
            .tab_shown(shell.win)
            .unwrap()
            .current();
        assert_eq!(pane.kind(), PaneKind::Chat);
        assert_eq!(pane.chat(), None, "no thread of the agent host's");
        let chat = pane.cli_chat().unwrap();
        assert_eq!(chat.terminal, None, "none open yet");
        chat.chat.clone()
    });
    (window, shell, chat)
}

/// What opens the chat's CLI for its pane now, if it's to open.
fn opening(shell: &Entity<Shell>, chat: &CliChat, cx: &mut TestAppContext) -> Option<Program> {
    shell
        .update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, cx| shared.chat_opening(chat, cx))
        })
        .map(|(host, request)| {
            assert_eq!(host, HostId::This, "on this machine");
            request.program.expect("a program")
        })
}

/// The daemon's record of the chat's terminal, running as `handle` in the checkout selected.
fn record(
    shell: &Entity<Shell>,
    handle: &str,
    chat: &CliChat,
    cx: &mut TestAppContext,
) -> TerminalRecord {
    let worktree = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .branch(shell.win)
            .unwrap()
            .worktree
            .path
            .clone()
    });
    let mut record = terminal_record(handle, worktree.to_str().unwrap(), Status::Prompt, "");
    record.chat = Some(chat.clone());
    record
}

/// The daemon says it opened the chat's terminal, as `handle`, for its pane.
fn running(shell: &Entity<Shell>, handle: &str, chat: &CliChat, cx: &mut TestAppContext) {
    let record = record(shell, handle, chat, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminals.heard_of(&record);
            assert!(shared.workspace.open_cli_chat(HostId::This, &chat.id, term(handle)));
            cx.notify();
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_chat_in_a_providers_cli_opens_as_the_chats_one_command(cx: &mut TestAppContext) {
    let (_, shell, chat) = chatting("cli-chat-opens", cx);
    assert_eq!(chat.provider, "claude");
    assert_eq!(opening(&shell, &chat, cx), Some(Program::Chat(chat)));
}

#[gpui_kit::test]
fn closing_its_tab_ends_its_terminal_without_asking_and_it_opens_again_as_the_chat(
    cx: &mut TestAppContext,
) {
    let (window, shell, chat) = chatting("cli-chat-closes", cx);
    running(&shell, "term_chat", &chat, cx);

    let ended = window
        .update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let at = (shell.shared.read(cx).workspace)
                    .shown_tab(shell.win)
                    .unwrap();
                shell.close_tab_at(at, window, cx);
                (shell.shared).update(cx, |shared, _| {
                    shared.terminals.retain(&shared.workspace).ended
                })
            })
        })
        .unwrap();
    assert!(
        !cx.has_pending_prompt(),
        "a shell's question isn't a chat's"
    );
    assert_eq!(ended, [term("term_chat")]);
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        assert_eq!(workspace.cli_chats().count(), 0);
        assert_eq!(workspace.closed_terminals().count(), 0, "it's no shell to start again");
    });

    window
        .update(cx, |_, window, cx| {
            shell.update(cx, |shell, cx| shell.reopen_closed_tab(window, cx))
        })
        .unwrap();
    assert!(
        opening(&shell, &chat, cx).is_none(),
        "the terminal that's ending isn't one to attach to"
    );
    let closed = Event {
        handle: Handle("term_chat".into()),
        version: crate::test_support::next_version(),
        kind: EventKind::Closed,
    };
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminal_notice(HostId::This, &closed, cx);
        });
    });
    assert_eq!(
        opening(&shell, &chat, cx),
        Some(Program::Chat(chat)),
        "the tab brought back opens its chat again once the old terminal is gone"
    );
}

#[gpui_kit::test]
fn a_chats_terminal_the_daemon_lists_keeps_its_pane_or_gets_one(cx: &mut TestAppContext) {
    let (_, shell, chat) = chatting("cli-chat-listed", cx);
    running(&shell, "term_chat", &chat, cx);
    let listed = |record: &TerminalRecord, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, _| shared.chat_listed(HostId::This, record));
        });
        shell.read_with(cx, |shell, cx| {
            let chats =
                (shell.shared.read(cx).workspace.cli_chats()).map(|(_, pane)| pane.chat.id.clone());
            chats.collect::<Vec<_>>()
        })
    };
    let shown = record(&shell, "term_chat", &chat, cx);
    assert_eq!(listed(&shown, cx), std::slice::from_ref(&chat.id), "its pane shows it");

    let other = cli_chat::mint("claude");
    let mut ended = record(&shell, "term_ended", &other, cx);
    ended.exit = Some(Exit {
        code: Some(0),
        signal: None,
        daemon_restart: false,
        ended_ms: None,
    });
    assert_eq!(listed(&ended, cx), std::slice::from_ref(&chat.id), "nothing runs to show");
    let elsewhere = record(&shell, "term_elsewhere", &other, cx);
    let mut panes = listed(&elsewhere, cx);
    panes.sort();
    let mut expected = vec![chat.id.clone(), other.id.clone()];
    expected.sort();
    assert_eq!(panes, expected, "a chat running with no pane, as elsewhere opened, gets one");
    let again = listed(&elsewhere, cx);
    assert_eq!(again.len(), 2, "and only one");
}

#[gpui_kit::test]
fn a_chat_let_go_of_is_forgotten_only_from_a_list_caught_up_that_has_no_terminal_of_it(
    cx: &mut TestAppContext,
) {
    let (window, shell, chat) = chatting("cli-chat-forgotten", cx);
    running(&shell, "term_chat", &chat, cx);
    reports(&shell, &chat, CliChatState::Idle, "Done.", cx);
    let remembered = |cx: &mut TestAppContext| {
        let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chats().clone());
        chats.read_with(cx, |chats, _| chats.cli_summary(&chat.id).is_some())
    };
    close_shown(window, &shell, cx);
    assert!(remembered(cx), "the terminals heard aren't a list caught up");

    let still = record(&shell, "term_chat", &chat, cx);
    let summary = |record: TerminalRecord| TerminalSummary {
        record,
        preview: String::new(),
    };
    let listed = |listed: Listed, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            (shell.shared).update(cx, |shared, cx| shared.listed(HostId::This, listed, cx));
        });
    };
    listed(Listed::Terminals(vec![summary(still)]), cx);
    assert!(remembered(cx), "its terminal still runs, being closed");
    shell.read_with(cx, |shell, cx| {
        let chats = shell.shared.read(cx).workspace.cli_chats().count();
        assert_eq!(chats, 0, "and gets no pane back");
    });

    listed(Listed::Terminals(Vec::new()), cx);
    assert!(remembered(cx), "its closed tab, which ⌘⇧T opens again, still holds it");
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.take_closed(|_| true);
            shared.forget_cli_chats_gone(cx);
        });
    });
    assert!(!remembered(cx), "a list caught up with no terminal of it: it can't come back");
}

#[gpui_kit::test]
fn a_terminal_tab_closed_the_same_way_ends_nothing_of_a_chats(cx: &mut TestAppContext) {
    let root = repo("cli-chat-not-a-shell", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let record = terminal_record("zsh", root.to_str().unwrap(), Status::Prompt, "");
    crate::terminals::stop::tests::tab(&shell, &record, cx);
    close_shown(window, &shell, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| {
            assert_eq!(shared.terminals.retain(&shared.workspace).ended, []);
        });
    });
}

/// The chat's CLI says it's in `state`, having last said `said`.
fn reports(shell: &Entity<Shell>, chat: &CliChat, state: CliChatState, said: &str, cx: &mut TestAppContext) {
    let summary = CliChatSummary {
        chat: CliChatId(chat.id.clone()),
        provider: chat.provider.clone(),
        state,
        title: None,
        said: Some(said.to_owned()),
        beside: Beside::default(),
    };
    let chats = shell.read_with(cx, |shell, cx| shell.shared.read(cx).chats().clone());
    chats.update(cx, |chats, cx| chats.heard_cli(summary, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn its_row_says_how_its_cli_is_doing_while_its_terminal_runs(cx: &mut TestAppContext) {
    let (_, shell, chat) = chatting("cli-chat-row", cx);
    running(&shell, "term_chat", &chat, cx);
    let row = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, cx| {
            shell.shared.read(cx).tab_activity(
                (shell.shared.read(cx).workspace)
                    .tab_shown(shell.win)
                    .unwrap(),
                cx,
            )
        })
    };
    assert!(!row(cx).work.any(), "nothing's known until its CLI says");

    reports(&shell, &chat, CliChatState::Working, "On it.", cx);
    let working = row(cx);
    assert!(working.work.turn);
    assert_eq!(working.attention, None);

    reports(&shell, &chat, CliChatState::NeedsYou, "May I?", cx);
    assert_eq!(row(cx).attention, Some(Attention::NeedsYou));

    let worktree = shell.read_with(cx, |shell, cx| {
        let shared = shell.shared.read(cx);
        let unit = shared.workspace.branch(shell.win).unwrap();
        assert_eq!(shared.terminal_count(&unit.seat()), 0);
        unit.worktree.path.clone()
    });
    let mut ended = record(&shell, "term_chat", &chat, cx);
    ended.status = Status::Exited;
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminals.heard_of(&ended);
            cx.notify();
        });
    });
    assert_eq!(row(cx).attention, None, "a CLI that ended waits for nobody");
    assert!(worktree.is_dir());
}

#[gpui_kit::test]
fn closing_a_chat_whose_cli_is_at_work_asks_first(cx: &mut TestAppContext) {
    let (window, shell, chat) = chatting("cli-chat-asks", cx);
    running(&shell, "term_chat", &chat, cx);
    reports(&shell, &chat, CliChatState::Working, "On it.", cx);
    close_shown(window, &shell, cx);
    assert!(cx.has_pending_prompt(), "closing stops what it's at");
    assert_eq!(
        shell.read_with(cx, |shell, cx| (shell.shared.read(cx).workspace)
            .cli_chats()
            .count()),
        1
    );
}

#[gpui_kit::test]
fn a_chats_cli_waits_for_the_host_to_be_reached_and_no_longer_than_that(cx: &mut TestAppContext) {
    let (_, shell, chat) = chatting("cli-chat-waits", cx);
    let root = repo("cli-chat-waits-host", &[]);
    let dir = DaemonDir::new(root, "host");
    let never = || Command::new("/nonexistent/koyo-agent-host");
    let own = OwnHost::new(dir, env!("CARGO_PKG_VERSION"), never).unwrap();
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            (shared.chats().clone()).update(cx, |chats, cx| chats.use_own(own, cx));
        });
    });
    assert!(
        opening(&shell, &chat, cx).is_none(),
        "the host hasn't the app's settings before the app reached it"
    );
    cx.run_until_parked();
    assert!(
        opening(&shell, &chat, cx).is_some(),
        "a host that can't be reached holds nothing up: the command says so"
    );
}

#[gpui_kit::test]
fn a_message_asked_of_a_new_chat_in_a_cli_is_kept_for_the_host_until_its_terminal_opens(
    cx: &mut TestAppContext,
) {
    let (_, shell, _) = chatting("cli-chat-asked", cx);
    let chat = shell.update(cx, |shell, cx| {
        shell.ask_new_chat("fix the build".to_owned(), cx);
        let pane = (shell.shared.read(cx).workspace)
            .tab_shown(shell.win)
            .unwrap()
            .current();
        assert_eq!(pane.chat(), None, "no thread of the agent host's");
        let chat = pane.cli_chat().unwrap().chat.clone();
        let asked = shell.shared.read(cx).terminals.asked.get(&chat.id);
        assert!(matches!(asked, Some(FirstMessage::Waiting(text)) if text == "fix the build"));
        chat
    });
    assert!(
        opening(&shell, &chat, cx).is_some(),
        "with no host to tell, the chat opens without it"
    );
    shell.read_with(cx, |shell, cx| {
        assert!(shell.shared.read(cx).terminals.asked.is_empty());
    });
}
