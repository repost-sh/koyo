//! The Environment panel's **Save** beside a set-up's chat: the environment saved to this Mac,
//! its commit by whom git commits as in the project's checkout here, refused in git's words
//! when git can't say; its steps as the server says them; and a failed save sent to the agent.

use gpui_kit::{Entity, TestAppContext};
use koyo_workspace_control::{
    ContainerState, Environment, Identity, Pace, ProjectPart, Save, SaveFailure, SaveStep,
    Signature,
};
use serde_json::Value;

use super::{
    Call, MADE, Offer, Rig, THIS, making, nothing_yet, started, to_agent, until, written,
};
use crate::checklist::{Line, Mark};
use crate::test_support::with_shell;
use crate::keyboard::Intent;
use crate::right_panel::environment::EnvironmentPanel;
use crate::right_panel::ToggleEnvironment;
use crate::shell::Shell;
use crate::test_support::{
    act, center_of, click, click_pane, git, hover, keyboard_in, terminal_listed,
};

#[gpui_kit::test]
fn save_saves_to_this_mac_by_whom_git_says_and_send_to_agent_says_what_failed(cx: &mut TestAppContext) {
    let rig = started("set-up-environment-save", false, cx);
    until(cx, "its chat made", |_| {
        !rig.agent.of("CreateThread").is_empty()
    });
    let followed = Call::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.tell(nothing_yet());
    let made = making(&rig.name);
    until(cx, "the panel", |cx| rig.said(cx) == Some(made.clone()));
    rig.container(ContainerState::Running);
    until(cx, "told once it runs", |_| {
        !rig.agent.of("SendTurn").is_empty()
    });
    let nothing = (None, None, Vec::new(), None, None);
    until(cx, "nothing written to save", |cx| rig.said(cx) == Some(nothing.clone()));
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let done = (None, None, Vec::new(), None, Some(Offer::Save));
    until(cx, "written, the agent done", |cx| rig.said(cx) == Some(done.clone()));

    let panel = rig.panel(cx).unwrap();
    saved_by_whom_git_says(&rig, &panel, cx);

    rig.tell(Environment {
        written: written(),
        save: Save::Saving {
            done: vec![SaveStep::Container],
            step: SaveStep::Install,
            pace: Pace {
                since: Pace::now() + 60,
                count: None,
                takes: None,
                after: None,
            },
        },
    });
    let saving = (
        None,
        None,
        vec![
            Line::marked(Mark::Done, "Trying it in a fresh container"),
            Line::marked(Mark::Working, "Installing"),
        ],
        None,
        None,
    );
    until(cx, "being saved", |cx| rig.said(cx) == Some(saving.clone()));

    let output = "ERR_PNPM_NO_LOCKFILE  Cannot install with \"frozen-lockfile\"";
    rig.tell(Environment {
        written: written(),
        save: Save::Failed {
            done: vec![SaveStep::Container],
            step: SaveStep::Install,
            failure: SaveFailure::Project {
                part: ProjectPart::Install,
                detail: "install exited with 1".into(),
                output: output.into(),
            },
        },
    });
    let failed = (
        None,
        None,
        vec![
            Line::marked(Mark::Done, "Trying it in a fresh container"),
            Line::marked(Mark::Failed, "Installing"),
            Line::said("Couldn't make the environment: install failed."),
        ],
        Some(output.to_owned()),
        Some(Offer::SendToAgent),
    );
    until(cx, "the save failed", |cx| rig.said(cx) == Some(failed.clone()));
    panel.update(cx, EnvironmentPanel::send_to_agent);
    until(cx, "sent to the agent", |_| {
        rig.agent.of("SendTurn").len() == 2
    });
    let sent = rig.agent.of("SendTurn").remove(1);
    assert_eq!(sent["threadId"], MADE);
    let text = to_agent("install exited with 1", output);
    assert_eq!(sent["prompt"]["text"], Value::String(text));
}

/// CL-D-04 (D-39): a terminal has the keyboard beside the Environment panel, focus following the
/// mouse. The pointer comes over **Save** and Save is pressed; the same for **Send to Agent**;
/// the panel is closed and opened again. The keyboard is in the terminal throughout, as the panel
/// takes no key, and the person is in the panel while the pointer is over it, as in any panel.
#[gpui_kit::test]
fn save_and_send_to_agent_pressed_leave_the_keyboard_in_the_terminal(cx: &mut TestAppContext) {
    let rig = started("set-up-environment-save-keys", false, cx);
    until(cx, "its chat made", |_| {
        !rig.agent.of("CreateThread").is_empty()
    });
    rig.tell(nothing_yet());
    rig.container(ContainerState::Running);
    until(cx, "told once it runs", |_| {
        !rig.agent.of("SendTurn").is_empty()
    });
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let offered = |offer: Offer, cx: &mut TestAppContext| rig.said(cx).is_some_and(|said| said.4 == Some(offer));
    until(cx, "Save offered", |cx| offered(Offer::Save, cx));
    let terminal = terminal_with_the_keyboard(&rig, cx);
    let mut left = Vec::new();

    left.extend(over_the_offer_and_pressed(&rig, terminal, ["the pointer over Save", "Save pressed"], cx));
    let asked = |request: &Call| matches!(request, Call::SaveEnvironment { .. });
    until(cx, "the save asked", |_| rig.there.asked().iter().any(asked));

    rig.tell(Environment {
        written: written(),
        save: Save::Failed {
            done: vec![SaveStep::Container],
            step: SaveStep::Install,
            failure: SaveFailure::Project {
                part: ProjectPart::Install,
                detail: "install exited with 1".into(),
                output: "ERR_PNPM_NO_LOCKFILE".into(),
            },
        },
    });
    until(cx, "Send to Agent offered", |cx| offered(Offer::SendToAgent, cx));
    let said = ["the pointer over Send to Agent", "Send to Agent pressed"];
    left.extend(over_the_offer_and_pressed(&rig, terminal, said, cx));
    until(cx, "sent to the agent", |_| {
        rig.agent.of("SendTurn").len() == 2
    });

    click_pane(rig.window, terminal, cx);
    let shows = |cx: &TestAppContext| {
        rig.shell.read_with(cx, |shell, cx| shell.right_panel.shows(&shell.shared.read(cx).environments))
    };
    act(rig.window, ToggleEnvironment, cx);
    assert!(!shows(cx), "the panel closed");
    left.extend(away(&rig, "the panel closed", cx));
    act(rig.window, ToggleEnvironment, cx);
    assert!(shows(cx), "the panel opened");
    left.extend(away(&rig, "the panel opened", cx));

    assert_eq!(left, Vec::<&str>::new(), "the keyboard left the terminal");
}

/// A terminal listed in `rig`'s worktree, shown in a tab of its own beside the Environment panel
/// and given the keyboard: its pane.
fn terminal_with_the_keyboard(rig: &Rig, cx: &mut TestAppContext) -> u64 {
    let host = rig.seat().host;
    let listed = vec![terminal_listed("term_keys", "zsh", &rig.made)];
    let folders = std::slice::from_ref(&rig.made);
    rig.shell.update(cx, |shell, cx| {
        (shell.shared).update(cx, |shared, cx| shared.take_terminals(host, folders, listed, cx));
    });
    let terminal = rig.shell.read_with(cx, |shell, cx| {
        (shell.shared.read(cx).workspace).find_pane(|pane| pane.drawn_terminal().is_some()).map(|(_, pane)| pane)
    });
    let terminal = terminal.expect("the terminal's tab");
    with_shell(rig.window, &rig.shell, cx, |shell, window, cx| {
        shell.focus_pane(terminal, Intent::Launcher, window, cx);
    });
    assert!(away(rig, "the terminal given the keyboard", cx).is_none());
    terminal
}

/// `what` the person just did in `rig`'s window, if the keyboard isn't in the terminal after it.
fn away(rig: &Rig, what: &'static str, cx: &mut TestAppContext) -> Option<&'static str> {
    (!keyboard_in(rig.window, koyo_term::CONTEXT, cx)).then_some(what)
}

/// Presses in `terminal`, the person in it with the keyboard; moves the pointer over what the
/// Environment panel offers, which puts the person in the panel; and presses it. Which of the
/// two, as `said` names them, left the keyboard out of the terminal.
fn over_the_offer_and_pressed(
    rig: &Rig,
    terminal: u64,
    [over, pressed]: [&'static str; 2],
    cx: &mut TestAppContext,
) -> Vec<&'static str> {
    click_pane(rig.window, terminal, cx);
    assert!(away(rig, "the terminal pressed", cx).is_none());
    assert!(!rig.shell.read_with(cx, Shell::in_panel), "the person is in the terminal");
    let at = center_of(rig.window, "environment-offer", cx);
    hover(rig.window, at, cx);
    let over = away(rig, over, cx);
    assert!(rig.shell.read_with(cx, Shell::in_panel), "the person is in the panel");
    click(rig.window, "environment-offer", cx);
    over.into_iter().chain(away(rig, pressed, cx)).collect()
}

/// **Save** on `panel`, of `rig`'s worktree: refused in a line of Koyo's, with the line git ended
/// on and none of its advice, while git can't say who commits in the project's checkout here,
/// the server not asked; then saved to this Mac by whom git says commits there, its author and
/// committer each as git has them.
fn saved_by_whom_git_says(rig: &Rig, panel: &Entity<EnvironmentPanel>, cx: &mut TestAppContext) {
    git(&rig.here, &["config", "user.email", "ana@example.com"]);
    git(&rig.here, &["config", "user.name", ""]);
    panel.update(cx, |panel, cx| panel.save(rig.window, cx));
    let error = |cx: &TestAppContext| panel.read_with(cx, |panel, _| panel.error().map(str::to_owned));
    let unknown =
        "Couldn't save the environment: empty ident name (for <ana@example.com>) not allowed.";
    until(cx, "refused in a line", |cx| error(cx).is_some());
    assert_eq!(error(cx).as_deref(), Some(unknown));
    let asked_to_save = |request: &Call| matches!(request, Call::SaveEnvironment { .. });
    assert!(!rig.there.asked().iter().any(asked_to_save), "the server isn't asked");
    git(&rig.here, &["config", "user.name", "Ana Lima"]);
    git(&rig.here, &["config", "user.email", "ana@example.com"]);
    git(&rig.here, &["config", "author.email", "ana@home.example"]);
    panel.update(cx, |panel, cx| panel.save(rig.window, cx));
    let identity = |email: &str| Identity {
        name: "Ana Lima".into(),
        email: email.into(),
    };
    let saved = Call::SaveEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
        to: THIS,
        by: Signature {
            author: identity("ana@home.example"),
            committer: identity("ana@example.com"),
        },
    };
    until(cx, "saved, to this Mac, by whom git says", |_| rig.there.asked().contains(&saved));
    assert_eq!(error(cx), None);
}
