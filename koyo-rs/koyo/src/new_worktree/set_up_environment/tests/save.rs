//! The Environment panel's **Save** beside a set-up's chat: the environment saved to this Mac,
//! its commit by whom git commits as in the project's checkout here, refused in git's words
//! when git can't say; its steps as the server says them; and a failed save sent to the agent.

use gpui_kit::{Entity, TestAppContext};
use koyo_workspace_control::{
    ContainerState, Environment, Identity, Request, Save, SaveFailure, SaveStep, Signature,
};
use serde_json::Value;

use super::{
    MADE, Offer, Rig, THIS, making, nothing_yet, started, to_agent, until, written,
};
use crate::checklist::{Line, Mark};
use crate::right_panel::environment::EnvironmentPanel;
use crate::test_support::git;

#[gpui_kit::test]
fn save_saves_to_this_mac_by_whom_git_says_and_send_to_agent_says_what_failed(cx: &mut TestAppContext) {
    let rig = started("set-up-environment-save", false, cx);
    until(cx, "its chat made", |_| !rig.agent.of("threads.create").is_empty());
    let followed = Request::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.tell(nothing_yet());
    let made = making(&rig.name);
    until(cx, "the panel", |cx| rig.said(cx) == Some(made.clone()));
    rig.container(ContainerState::Running);
    until(cx, "told once it runs", |_| !rig.agent.of("turns.send").is_empty());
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
        },
    });
    let step = |mark, words| Line {
        step: true,
        ..Line::marked(mark, words)
    };
    let saving = (
        None,
        None,
        vec![
            Line::marked(Mark::Working, "Making the environment from scratch"),
            step(Mark::Done, "Making the container"),
            step(Mark::Working, "Installing dependencies"),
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
                detail: "install exited with 1".into(),
                output: output.into(),
            },
        },
    });
    let failed = (
        None,
        None,
        vec![
            Line::marked(Mark::Failed, "Making the environment from scratch"),
            step(Mark::Done, "Making the container"),
            step(Mark::Failed, "Installing dependencies"),
            Line::said("Couldn't make the environment: install failed."),
        ],
        Some(output.to_owned()),
        Some(Offer::SendToAgent),
    );
    until(cx, "the save failed", |cx| rig.said(cx) == Some(failed.clone()));
    panel.update(cx, EnvironmentPanel::send_to_agent);
    until(cx, "sent to the agent", |_| rig.agent.of("turns.send").len() == 2);
    let sent = rig.agent.of("turns.send").remove(1);
    assert_eq!(sent["threadId"], MADE);
    let text = to_agent("install exited with 1", output);
    assert_eq!(sent["prompt"]["text"], Value::String(text));
}

/// **Save** on `panel`, of `rig`'s worktree: refused in git's words while git can't say who
/// commits in the project's checkout here, the server not asked; then saved to this Mac by whom
/// git says commits there, its author and committer each as git has them.
fn saved_by_whom_git_says(rig: &Rig, panel: &Entity<EnvironmentPanel>, cx: &mut TestAppContext) {
    git(&rig.here, &["config", "user.name", ""]);
    panel.update(cx, EnvironmentPanel::save);
    let error = |cx: &TestAppContext| panel.read_with(cx, |panel, _| panel.error().map(str::to_owned));
    let unknown = "Couldn't save the environment: Author identity unknown\n";
    until(cx, "refused in git's words", |cx| error(cx).is_some_and(|said| said.starts_with(unknown)));
    let asked_to_save = |request: &Request| matches!(request, Request::SaveEnvironment { .. });
    assert!(!rig.there.asked().iter().any(asked_to_save), "the server isn't asked");
    git(&rig.here, &["config", "user.name", "Ana Lima"]);
    git(&rig.here, &["config", "user.email", "ana@example.com"]);
    git(&rig.here, &["config", "author.email", "ana@home.example"]);
    panel.update(cx, EnvironmentPanel::save);
    let identity = |email: &str| Identity {
        name: "Ana Lima".into(),
        email: email.into(),
    };
    let saved = Request::SaveEnvironment {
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
