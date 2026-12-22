use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, Focusable as _, TestAppContext};
use koyo_term_control::{Event, EventKind, Status, TerminalRecord};

use super::busy;
use crate::keyboard::Intent;
use crate::model::{Grouped, TermRef};
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::terminals::budget::{no_daemon, terminal_shown};
use crate::test_support::{
    close_shown, draw, keyboard_at_window, repo, select, shell_on, shell_with,
    terminal_record as record, terminals_listed, with_shell,
};

/// Terminal `record`, the daemon having said so, joined its checkout's terminal group, which
/// shows it in the tab shown: the terminal.
pub(in crate::terminals) fn grouped(shell: &Entity<Shell>, record: &TerminalRecord, cx: &mut TestAppContext) -> TermRef {
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminals.heard_of(record);
            let terminal = TermRef {
                host: HostId::This,
                handle: record.handle.clone(),
            };
            let worktree = Seat::here(&record.worktree.as_ref().unwrap().path);
            let title = shared.terminal_title(&terminal);
            let grouped = Grouped {
                terminal: terminal.clone(),
                title,
            };
            shared.workspace.add_terminal(&worktree, grouped, true);
            cx.notify();
            terminal
        })
    })
}

/// Terminal `record`, the daemon having said so, in a tab of its own, shown: the terminal.
pub(in crate::terminals) fn tab(
    shell: &Entity<Shell>,
    record: &TerminalRecord,
    cx: &mut TestAppContext,
) -> TermRef {
    let terminal = grouped(shell, record, cx);
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, _| shared.workspace.detach_terminal(&terminal));
    });
    terminal
}

fn open(shell: &Entity<Shell>, terminal: &TermRef, cx: &mut TestAppContext) -> bool {
    shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .terminals_held()
            .any(|(_, held)| held == terminal)
    })
}

/// The pane that holds `terminal`, open or kept closed, if any does.
fn held_anywhere(shell: &Entity<Shell>, terminal: &TermRef, cx: &mut TestAppContext) -> bool {
    shell.read_with(cx, |shell, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        workspace.terminals_held().any(|(_, held)| held == terminal)
            || workspace.closed_terminals().any(|held| held == terminal)
    })
}

#[test]
fn only_a_shell_at_its_prompt_or_a_program_that_ended_is_safe_to_end() {
    let state = |status, reason| record("zsh", "/w", status, reason);
    assert!(!busy(&state(Status::Prompt, "")));
    assert!(!busy(&state(Status::Exited, "code 0")));
    assert!(busy(&state(Status::Running, "")));
    assert!(busy(&state(Status::NeedsInput, "bell")));
    assert!(busy(&state(Status::Unknown, "started")));
    assert!(busy(&state(Status::Quiet, "")));
}

#[gpui_kit::test]
fn closing_an_idle_terminal_asks_nothing_and_it_opens_again_as_a_new_shell(
    cx: &mut TestAppContext,
) {
    let root = repo("close-idle-terminal", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let worktree = root.to_str().unwrap();
    let terminal = tab(&shell, &record("zsh", worktree, Status::Prompt, ""), cx);

    close_shown(window, &shell, cx);
    assert!(!cx.has_pending_prompt());
    assert!(!open(&shell, &terminal, cx));
    assert!(held_anywhere(&shell, &terminal, cx), "kept closed, for ⌘⇧T");
    shell.read_with(cx, |shell, cx| {
        assert!(
            shell.shared.read(cx).terminals.renews(&terminal),
            "⌘⇧T has no terminal to attach to, so it starts a shell"
        );
    });
}

#[gpui_kit::test]
fn closing_a_busy_terminal_asks_and_cancelling_keeps_it(cx: &mut TestAppContext) {
    let root = repo("close-busy-terminal", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let worktree = root.to_str().unwrap();
    let record = record("server", worktree, Status::Running, "");
    let terminal = tab(&shell, &record, cx);

    close_shown(window, &shell, cx);
    let (question, detail) = cx.pending_prompt().expect("the person is asked");
    assert_eq!(question, "Close server?");
    assert!(detail.contains("server: "), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(open(&shell, &terminal, cx), "cancelling keeps the tab");

    close_shown(window, &shell, cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert!(!open(&shell, &terminal, cx), "agreeing closes it");
}

#[gpui_kit::test]
fn closing_a_terminal_group_asks_until_every_terminal_in_it_ended(cx: &mut TestAppContext) {
    let root = repo("close-terminal-group", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let worktree = root.to_str().unwrap();
    let zsh = grouped(&shell, &record("zsh", worktree, Status::Prompt, ""), cx);
    grouped(&shell, &record("web", worktree, Status::Exited, "code 0"), cx);

    close_shown(window, &shell, cx);
    let (question, detail) = cx
        .pending_prompt()
        .expect("a shell at its prompt still runs");
    assert_eq!(question, "Close zsh?", "only what hasn't ended is asked about");
    assert!(detail.contains("zsh: at the prompt."), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(open(&shell, &zsh, cx), "cancelling keeps the group");

    shell.update(cx, |shell, cx| {
        let ended = record("zsh", worktree, Status::Exited, "code 0");
        shell.shared.update(cx, |shared, _| shared.terminals.heard_of(&ended));
    });
    close_shown(window, &shell, cx);
    assert!(!cx.has_pending_prompt(), "every terminal ended: nothing to ask");
    assert!(!open(&shell, &zsh, cx));
}

#[gpui_kit::test]
fn closing_a_terminals_tab_lets_go_of_its_view_at_once(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("close-terminal-view", cx);
    terminal_shown(window, &shell, &root, cx);
    let terminal = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .terminals_held()
            .next()
            .unwrap()
            .1
            .clone()
    });

    close_shown(window, &shell, cx);
    assert!(!cx.has_pending_prompt());
    draw(window, cx);
    shell.read_with(cx, |shell, cx| {
        assert!(
            shell.shared.read(cx).terminals.view(&terminal).is_none(),
            "its view is let go"
        );
    });
    assert!(held_anywhere(&shell, &terminal, cx), "its terminal stays known, for ⌘⇧T");
}

/// The terminal of the tab shown.
fn shown(shell: &Entity<Shell>, cx: &mut TestAppContext) -> TermRef {
    shell.read_with(cx, |shell, cx| {
        let shared = shell.shared.read(cx);
        shared.shown(shell.win).expect("a terminal's tab shown").0
    })
}

/// Gives the pane of `terminal` the keyboard, as the launcher does.
fn keys_to(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    terminal: &TermRef,
    cx: &mut TestAppContext,
) {
    with_shell(window, shell, cx, |shell, window, cx| {
        let (_, pane) = (shell.shared.read(cx).workspace)
            .find_pane(|pane| pane.holds_terminal(terminal))
            .expect("its pane");
        shell.focus_pane(pane, Intent::Launcher, window, cx);
    });
}

/// Whether `terminal`'s view has the keyboard, once a few frames are drawn.
fn typing_in(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    terminal: &TermRef,
    cx: &mut TestAppContext,
) -> bool {
    for _ in 0..3 {
        draw(window, cx);
    }
    let typing = cx.update_window(window, |_, window, cx| {
        let view = shell.read(cx).shared.read(cx).terminals.view(terminal);
        view.is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx))
    });
    typing.unwrap()
}

/// The daemon says `terminal` closed.
fn closed_in_daemon(shell: &Entity<Shell>, terminal: &TermRef, cx: &mut TestAppContext) {
    let closed = Event {
        handle: terminal.handle.clone(),
        version: crate::test_support::next_version(),
        kind: EventKind::Closed,
    };
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminal_notice(HostId::This, &closed, cx);
        });
    });
}

/// Stop Terminal on the shell being typed in, or a program ending in it, has its daemon take
/// its tab away: the tab shown in its place has the keyboard then, as one closed with ⌘W does.
/// One taken away with the keyboard elsewhere leaves it there.
#[gpui_kit::test]
fn a_terminal_closed_in_its_daemon_with_the_keyboard_in_it_hands_it_to_the_tab_shown_in_its_place(
    cx: &mut TestAppContext,
) {
    let (window, shell, root) = shell_on("stop-keys", cx);
    no_daemon(&shell, cx);
    let listed = [("term_first", "zsh"), ("term_second", "zsh"), ("term_third", "zsh")];
    terminals_listed(&shell, &root, &listed, cx);
    draw(window, cx);
    let typed = shown(&shell, cx);
    keys_to(window, &shell, &typed, cx);
    assert!(typing_in(window, &shell, &typed, cx), "the terminal asked for");

    closed_in_daemon(&shell, &typed, cx);
    draw(window, cx);
    let instead = shown(&shell, cx);
    assert_ne!(instead, typed, "another tab shown in its place");
    assert!(typing_in(window, &shell, &instead, cx), "the tab shown in its place");

    (cx.update_window(window, |_, window, cx| {
        let root = shell.read(cx).focus.clone();
        window.focus(&root, cx);
    }))
    .unwrap();
    closed_in_daemon(&shell, &instead, cx);
    assert!(
        keyboard_at_window(window, &shell, cx),
        "it wasn't in the tab taken away"
    );
}
