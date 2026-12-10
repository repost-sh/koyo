//! A worktree in a container on a server as the window offers it (`docs/cloud.md` 6.1): what its
//! row says as its container is made, runs or failed, and what **Try Again** and **Restart
//! Container** ask of the server.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, TestAppContext};
use koyo_gateway_control::{DeviceId, System};
use koyo_workspace_control::{ContainerState, ContainerStep, Head, Listing, Request, WorktreeId};
use serde_json::Value;

use super::row::said;
use super::{RestartContainer, TryContainerAgain};
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Member};
use crate::model::BranchUnit;
use crate::place::HostId;
use crate::test_support::shell_on;
use crate::workspace_service::stand_in::{StandIn, checkout, keeping, main_checkout, until};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);

#[test]
fn the_row_marks_the_step_under_way_with_a_spinner_and_the_step_that_failed_with_an_x() {
    let worktree = koyo_git::Worktree {
        path: "/var/lib/koyo/work/monorepo-fix-login".into(),
        head: koyo_git::Head::Branch("fix-login".into()),
        is_main: false,
    };
    let row = |container: Option<ContainerState>| {
        let mut unit = BranchUnit::new(WorktreeId("w".into()), HostId::This, worktree.clone());
        unit.container = container;
        said(&unit, "monorepo")
    };
    let said = |mark, line: &str| Some(Line::marked(mark, line));
    let working = |step| Some(ContainerState::Working { step });
    let failed = |step, detail: &str| {
        Some(ContainerState::Failed {
            step,
            detail: detail.to_owned(),
        })
    };
    assert_eq!(row(None), None, "a folder, in no container");
    assert_eq!(
        row(working(ContainerStep::Environment)),
        said(Mark::Working, "Making monorepo's environment")
    );
    let container = said(Mark::Working, "Making the container");
    assert_eq!(row(working(ContainerStep::Container)), container);
    let install = said(Mark::Working, "Installing dependencies");
    assert_eq!(row(working(ContainerStep::Install)), install);
    assert_eq!(row(working(ContainerStep::Start)), said(Mark::Working, "Starting"));
    assert_eq!(row(Some(ContainerState::Running)), None, "nothing once it runs");
    assert_eq!(
        row(failed(ContainerStep::Install, "npm ci exited with 1")),
        said(Mark::Failed, "Couldn't install dependencies")
    );
    assert_eq!(
        row(failed(ContainerStep::Start, "start exited with 1")),
        said(Mark::Failed, "Couldn't start: start exited with 1."),
        "a later start that failed"
    );
}

#[gpui_kit::test]
fn try_again_and_restart_container_ask_the_server_the_worktree_is_on(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("containers-asked", cx);
    let project = PathBuf::from("/var/lib/koyo/projects/monorepo");
    let made = PathBuf::from("/var/lib/koyo/work/monorepo-fix-login");
    let fix = koyo_workspace_control::Worktree {
        container: Some(ContainerState::Failed {
            step: ContainerStep::Install,
            detail: "npm ci exited with 1".into(),
        }),
        ..checkout(&made, Head::Branch("fix-login".into()), false)
    };
    let worktree = fix.id.clone();
    let listed = Listing {
        worktrees: vec![main_checkout(&project), fix],
        user: None,
    };
    let holds = keeping(&[&project]);
    let (there, connect) = StandIn::serve(move |request| match request {
        Request::FollowWorktrees { .. } | Request::ListWorktrees { .. } => {
            Ok(serde_json::to_value(&listed).unwrap())
        }
        Request::TryContainerAgain { .. } | Request::RestartContainer { .. } => {
            Ok(Value::Object(serde_json::Map::new()))
        }
        other => holds(other),
    });
    let member = Member {
        system: Some(System::Linux),
        workspace: Box::new(connect),
        ..Member::unreachable(BUILDBOX, "buildbox")
    };
    cx.update(|cx| hosts::follow_pool(cx, Some((THIS, "Mac".to_owned())), vec![member]));
    let listed = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.unit_of(&worktree).is_some())
    };
    until(cx, "fix-login listed on buildbox", listed);
    let dispatch = |action: Box<dyn gpui_kit::Action>, cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| window.dispatch_action(action, cx)).unwrap();
        cx.run_until_parked();
    };

    dispatch(Box::new(TryContainerAgain(worktree.clone())), cx);
    let tried = Request::TryContainerAgain {
        project: project.clone(),
        worktree: worktree.clone(),
    };
    until(cx, "worktrees.tryAgain asked of buildbox", |_| there.asked().contains(&tried));

    dispatch(Box::new(RestartContainer(worktree.clone())), cx);
    let restarted = Request::RestartContainer { project, worktree };
    until(cx, "worktrees.restart asked of buildbox", |_| there.asked().contains(&restarted));
}
