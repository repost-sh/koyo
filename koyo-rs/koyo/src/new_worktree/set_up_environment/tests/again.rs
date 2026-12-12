//! A window opened again on the worktree an agent sets the project's environment up in, its
//! chat made in an earlier run: the Environment panel finds that chat as its server's agent host
//! lists it, made with the setup brief, says its agent is at work, and sends it a failed save.

use std::path::PathBuf;

use gpui_kit::TestAppContext;
use koyo_agent::protocol::methods::CreateParams;
use koyo_agent::protocol::model::{Brief, Mode, Thread};
use koyo_workspace_control::{
    ContainerState, Environment, Listing, Project, ProjectPart, Projects, Readiness, Request, Save,
    SaveFailure, SaveStep, WorktreeId,
};

use super::{
    BUILDBOX, MADE, Offer, Rig, agent_host, environment, json, main_checkout, pool, server,
    setting_up, thread_of, to_agent, until, written,
};
use crate::chat::chosen::Settings;
use crate::hosts::Member;
use crate::place::Seat;
use crate::providers::CLAUDE;
use crate::right_panel::View;
use crate::right_panel::environment::EnvironmentPanel;
use crate::test_support::shell_on;

#[gpui_kit::test]
fn a_window_opened_again_finds_the_setup_chat_by_its_brief(cx: &mut TestAppContext) {
    let (window, shell, here) = shell_on("set-up-environment-again", cx);
    let project = PathBuf::from("/var/lib/koyo/projects/monorepo");
    let made = PathBuf::from("/var/lib/koyo/work/monorepo-environment");
    let answer_key = Seat::here(&project).stand_in_key();
    let listed_there = vec![main_checkout(&project), environment(&made, ContainerState::Running)];
    let in_project = project.clone();
    let (there, member) = server((BUILDBOX, "buildbox"), Readiness::Ready, move |request| {
        match request {
            Request::ListProjects | Request::FollowProjects => Some(json(Projects {
                projects: vec![Project {
                    path: in_project.clone(),
                    key: answer_key.clone(),
                    name: "monorepo".into(),
                }],
            })),
            Request::FollowWorktrees { .. } | Request::ListWorktrees { .. } => {
                Some(json(Listing {
                    worktrees: listed_there.clone(),
                    user: None,
                }))
            }
            Request::FollowEnvironment { .. } => Some(serde_json::json!({})),
            _ => None,
        }
    });
    let setup = Settings {
        permission: Some(Mode::FullAccess),
        ..Settings::for_provider(CLAUDE)
    };
    let params = CreateParams {
        brief: Some(Brief::Environment),
        ..setup.to_create(&made)
    };
    let kept = Thread {
        tab_open: true,
        ..thread_of(params)
    };
    let agent = agent_host("set-up-environment-again-agent", true, Some(kept));
    let chats = agent.member(BUILDBOX, "buildbox").chats;
    pool(vec![Member { chats, ..member }], cx);
    let id = WorktreeId(made.display().to_string());
    let at = |cx: &mut TestAppContext| shell.read_with(cx, |shell, _| shell.workspace.unit_of(&id));
    until(cx, "buildbox lists the worktree", |cx| at(cx).is_some());

    let unit = at(cx).unwrap();
    shell.update(cx, |shell, cx| shell.toggle_in(unit, View::Environment, cx));
    let rig = Rig {
        window,
        shell: shell.clone(),
        there,
        agent,
        here,
        project,
        made,
        id,
        name: "monorepo".into(),
    };
    let followed = Request::FollowEnvironment {
        project: rig.project.clone(),
        worktree: rig.id.clone(),
    };
    until(cx, "the panel follows it", |_| rig.there.asked().contains(&followed));
    rig.tell(Environment {
        written: written(),
        save: Save::Unsaved,
    });
    let working = setting_up("monorepo");
    until(cx, "its agent at work", |cx| rig.said(cx) == Some(working.clone()));

    let output = "Error: connect ECONNREFUSED 127.0.0.1:5432";
    rig.tell(Environment {
        written: written(),
        save: Save::Failed {
            done: vec![SaveStep::Container, SaveStep::Install],
            step: SaveStep::Start,
            failure: SaveFailure::Project {
                part: ProjectPart::Start,
                detail: "start exited with 1".into(),
                output: output.into(),
            },
        },
    });
    let failed = |cx: &TestAppContext| rig.said(cx).and_then(|said| said.4);
    until(cx, "Send to Agent", |cx| failed(cx) == Some(Offer::SendToAgent));
    let panel = rig.panel(cx).unwrap();
    panel.update(cx, EnvironmentPanel::send_to_agent);
    until(cx, "sent to the setup's chat", |_| !rig.agent.of("turns.send").is_empty());
    let sent = rig.agent.of("turns.send").remove(0);
    assert_eq!(sent["threadId"], MADE);
    let text = to_agent("start exited with 1", output);
    assert_eq!(sent["prompt"]["text"], serde_json::Value::String(text));
}
