use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, Focusable as _, TestAppContext};
use koyo_term::Source;
use koyo_term_control::{
    Control, Event, EventKind, Handle, NameFrom, Status, TerminalRecord,
};

use super::busy;
use crate::keyboard::Intent;
use crate::place::{HostId, Seat};
use crate::shell::Shell;
use crate::terminals::budget::{no_daemon, terminal_shown};
use crate::terminals::states::State;
use crate::test_support::{
    close_shown, draw, keyboard_at_window, repo, select, shell_on, shell_with,
    terminal_record as record, terminals_listed, with_shell,
};

/// A terminal tab showing `record`, the daemon having said so; its id.
pub(in crate::terminals) fn tab(shell: &Entity<Shell>, record: &TerminalRecord, cx: &mut TestAppContext) -> u64 {
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.terminals.heard_of(record);
            let source = Source::Existing {
                handle: record.handle.clone(),
                name: record.name.clone(),
                name_from: record.name_from,
            };
            let id = shared.terminals.add(HostId::This, source);
            let worktree = Seat::here(&record.worktree.as_ref().unwrap().path);
            shared
                .workspace
                .add_terminal_tab(&worktree, id, record.name.clone().into(), true);
            cx.notify();
            id
        })
    })
}

fn open(shell: &Entity<Shell>, id: u64, cx: &mut TestAppContext) -> bool {
    shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .terminal_tabs()
            .any(|(_, tab)| tab == id)
    })
}

#[test]
fn only_a_shell_at_its_prompt_or_a_program_that_ended_is_safe_to_end() {
    let state = |status, reason: &str| State {
        name: "zsh".into(),
        worktree: None,
        status,
        reason: reason.into(),
        control: Control::default(),
        pid: None,
        chat: None,
        name_from: NameFrom::Made,
    };
    assert!(!busy(&state(Status::Idle, "prompt")));
    assert!(!busy(&state(Status::Exited, "exited 0")));
    assert!(busy(&state(Status::Running, "command running")));
    assert!(busy(&state(Status::NeedsInput, "bell")));
    assert!(busy(&state(Status::Unknown, "started")));
    assert!(busy(&state(Status::Idle, "quiet")));
}

#[gpui_kit::test]
fn closing_an_idle_terminal_asks_nothing_and_it_opens_again_as_a_new_shell(
    cx: &mut TestAppContext,
) {
    let root = repo("close-idle-terminal", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let worktree = root.to_str().unwrap();
    let id = tab(&shell, &record("zsh", worktree, Status::Idle, "prompt"), cx);

    close_shown(window, &shell, cx);
    assert!(!cx.has_pending_prompt());
    assert!(!open(&shell, id, cx));
    shell.read_with(cx, |shell, cx| {
        assert!(
            matches!(
                (shell.shared.read(cx).terminals.sources.get(&id)).map(|shown| &shown.source),
                Some(Source::Open(_))
            ),
            "⌘⇧T has no terminal to attach to, so it starts a shell"
        );
        assert_eq!(
            (shell.shared.read(cx))
                .terminals
                .tab_of(HostId::This, &Handle("zsh".into())),
            None
        );
    });
}

#[gpui_kit::test]
fn closing_a_busy_terminal_asks_and_cancelling_keeps_it(cx: &mut TestAppContext) {
    let root = repo("close-busy-terminal", &[("README.md", "hi\n")]);
    let (window, shell) = shell_with(&[&root], cx);
    select(&shell, &root, cx);
    let worktree = root.to_str().unwrap();
    let record = record("server", worktree, Status::Running, "command running");
    let id = tab(&shell, &record, cx);

    close_shown(window, &shell, cx);
    let (question, detail) = cx.pending_prompt().expect("the person is asked");
    assert_eq!(question, "Close server?");
    assert!(detail.contains("server: "), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(open(&shell, id, cx), "cancelling keeps the tab");
    shell.read_with(cx, |shell, cx| {
        assert_eq!(
            (shell.shared.read(cx).terminals).tab_of(HostId::This, &record.handle),
            Some(id)
        );
    });

    close_shown(window, &shell, cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Close");
    cx.run_until_parked();
    assert!(!open(&shell, id, cx), "agreeing closes it");
    shell.read_with(cx, |shell, cx| {
        assert_eq!(
            (shell.shared.read(cx).terminals).tab_of(HostId::This, &record.handle),
            None
        );
    });
}

#[gpui_kit::test]
fn closing_a_terminals_tab_lets_go_of_its_view_at_once(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("close-terminal-view", cx);
    terminal_shown(window, &shell, &root, cx);
    let id = shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace)
            .terminal_tabs()
            .next()
            .unwrap()
            .1
    });

    close_shown(window, &shell, cx);
    assert!(!cx.has_pending_prompt());
    draw(window, cx);
    shell.read_with(cx, |shell, cx| {
        assert!(
            shell.shared.read(cx).terminals.view(id).is_none(),
            "its view is let go"
        );
        assert!(
            shell.shared.read(cx).terminals.sources.contains_key(&id),
            "its terminal stays known, for ⌘⇧T"
        );
    });
}

/// The terminal of the tab shown, by its id, and what its daemon knows it by.
fn shown(shell: &Entity<Shell>, cx: &mut TestAppContext) -> (u64, Handle) {
    shell.read_with(cx, |shell, cx| {
        let shared = shell.shared.read(cx);
        let id = shared.shown(shell.win).expect("a terminal's tab shown").0;
        let handle = shared.terminals.handle_of(id);
        (id, handle.expect("a terminal the daemon named").clone())
    })
}

/// Gives the pane of terminal `id` the keyboard, as the launcher does.
fn keys_to(window: AnyWindowHandle, shell: &Entity<Shell>, id: u64, cx: &mut TestAppContext) {
    with_shell(window, shell, cx, |shell, window, cx| {
        let (_, pane) = (shell.shared.read(cx).workspace)
            .find_pane(|pane| pane.terminal() == Some(id))
            .expect("its pane");
        shell.focus_pane(pane, Intent::Launcher, window, cx);
    });
}

/// Whether terminal `id`'s view has the keyboard, once a few frames are drawn.
fn typing_in(
    window: AnyWindowHandle,
    shell: &Entity<Shell>,
    id: u64,
    cx: &mut TestAppContext,
) -> bool {
    for _ in 0..3 {
        draw(window, cx);
    }
    let typing = cx.update_window(window, |_, window, cx| {
        let view = shell.read(cx).shared.read(cx).terminals.view(id);
        view.is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx))
    });
    typing.unwrap()
}

/// The daemon says terminal `handle` closed.
fn closed_in_daemon(shell: &Entity<Shell>, handle: Handle, cx: &mut TestAppContext) {
    let closed = Event {
        handle,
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
    let (typed, handle) = shown(&shell, cx);
    keys_to(window, &shell, typed, cx);
    assert!(typing_in(window, &shell, typed, cx), "the terminal asked for");

    closed_in_daemon(&shell, handle, cx);
    draw(window, cx);
    let (instead, handle) = shown(&shell, cx);
    assert_ne!(instead, typed, "another tab shown in its place");
    assert!(typing_in(window, &shell, instead, cx), "the tab shown in its place");

    (cx.update_window(window, |_, window, cx| {
        let root = shell.read(cx).focus.clone();
        window.focus(&root, cx);
    }))
    .unwrap();
    closed_in_daemon(&shell, handle, cx);
    assert!(
        keyboard_at_window(window, &shell, cx),
        "it wasn't in the tab taken away"
    );
}
