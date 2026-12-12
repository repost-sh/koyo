//! A worktree in a container on a server as the window offers it (`docs/cloud.md` 6.1): what its
//! row says as its container is made, runs or failed, what **Try Again** and **Restart
//! Container** ask of the server, and that a press on **Try Again** leaves the keyboard where it
//! was.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use koyo_gateway_control::{DeviceId, System};
use koyo_workspace_control::{
    ContainerState, ContainerStep, Environment, Head, Listing, Pace, Request, Save, WorktreeId,
    Written,
};
use serde_json::Value;

use super::row::said;
use super::{Opening, RestartContainer, TryContainerAgain};
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Member, Pool};
use crate::model::{BranchUnit, Pane, PaneKind, Tab};
use crate::place::HostId;
use crate::right_panel::environment::{self, Setup};
use crate::shell::Shell;
use crate::test_support::{
    PROMPT, click, draw, keyboard_in, press_prompt, shell_on, shell_on_chat, under_way,
};
use crate::workspace_service::stand_in::{StandIn, checkout, keeping, main_checkout, until};

const THIS: DeviceId = DeviceId::from_bytes([1; 32]);
const BUILDBOX: DeviceId = DeviceId::from_bytes([2; 32]);
/// When the rows are read, in seconds since 1970.
const NOW: u64 = 1_781_000_000;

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
        said(&unit, "monorepo", NOW)
    };
    let said = |mark, line: &str| Some(Line::marked(mark, line));
    let working = |step| {
        let pace = under_way(NOW);
        Some(ContainerState::Working { step, pace })
    };
    let failed = |step, detail: &str| {
        Some(ContainerState::Failed {
            step,
            detail: detail.to_owned(),
        })
    };
    assert_eq!(row(None), None, "a folder, in no container");
    assert_eq!(
        row(working(ContainerStep::Environment)),
        said(Mark::Working, "Building the environment")
    );
    let container = said(Mark::Working, "Making the container");
    assert_eq!(row(working(ContainerStep::Container)), container);
    let install = said(Mark::Working, "Installing");
    assert_eq!(row(working(ContainerStep::Install)), install);
    let services = said(Mark::Working, "Starting services");
    assert_eq!(row(working(ContainerStep::Services)), services);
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

#[test]
fn the_step_under_way_says_how_long_it_s_taken_and_what_s_left_beside_it() {
    let worktree = koyo_git::Worktree {
        path: "/var/lib/koyo/work/monorepo-fix-login".into(),
        head: koyo_git::Head::Branch("fix-login".into()),
        is_main: false,
    };
    let mut unit = BranchUnit::new(WorktreeId("w".into()), HostId::This, worktree);
    let pace = Pace {
        takes: Some(180),
        after: Some(150),
        ..under_way(NOW)
    };
    let step = ContainerStep::Install;
    unit.container = Some(ContainerState::Working { step, pace });
    let installing = Line::marked(Mark::Working, "Installing");
    assert_eq!(said(&unit, "monorepo", NOW), Some(installing.clone()), "its first second");
    let left = Some("1m 42s · about 4 min left".to_owned());
    assert_eq!(said(&unit, "monorepo", NOW + 102), Some(installing.beside(left)));
}

/// The worktree an agent sets its project's environment up in, on `koyo/environment`, says its
/// container's making as its Environment panel does, at every step.
#[test]
fn the_setups_row_says_its_container_being_made_as_its_panel_does() {
    let worktree = koyo_git::Worktree {
        path: "/var/lib/koyo/work/monorepo-environment".into(),
        head: koyo_git::Head::Branch("koyo/environment".into()),
        is_main: false,
    };
    let nothing_yet = Environment {
        written: Written::default(),
        save: Save::Unsaved,
    };
    let making = Setup {
        making: true,
        agent: None,
    };
    let merge = environment::Merge::default();
    let panel = environment::said(&nothing_yet, (&making, &merge), "monorepo", NOW).working;
    let panel = panel.map(|words| Line::marked(Mark::Working, words));
    for step in [
        ContainerStep::Environment,
        ContainerStep::Container,
        ContainerStep::Install,
        ContainerStep::Start,
    ] {
        let mut unit = BranchUnit::new(WorktreeId("e".into()), HostId::This, worktree.clone());
        let pace = under_way(NOW);
        unit.container = Some(ContainerState::Working { step, pace });
        assert_eq!(said(&unit, "monorepo", NOW), panel, "{step:?}");
    }
}

/// fix-login, a worktree on buildbox whose container couldn't install its dependencies, listed
/// in `shell`'s window, and the stand-in for buildbox's service, which takes **Try Again** and
/// **Restart Container**: the stand-in, the worktree, and its project's folder there.
fn failed_on_buildbox(
    shell: &Entity<Shell>,
    cx: &mut TestAppContext,
) -> (StandIn, WorktreeId, PathBuf) {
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
    cx.update(|cx| hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members: vec![member] })));
    let listed = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, _| shell.workspace.unit_of(&worktree).is_some())
    };
    until(cx, "fix-login listed on buildbox", listed);
    (there, worktree, project)
}

#[gpui_kit::test]
fn try_again_and_restart_container_ask_the_server_the_worktree_is_on(cx: &mut TestAppContext) {
    let (window, shell, _) = shell_on("containers-asked", cx);
    let (there, worktree, project) = failed_on_buildbox(&shell, cx);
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

/// A press on **Try Again** asks the server and leaves the keyboard where it was, as a button on
/// the glass does: what the person types next goes on into what they were typing in, in CL-B-08
/// a terminal, here a chat's prompt.
#[gpui_kit::test]
fn a_press_on_try_again_leaves_the_keyboard_where_it_was(cx: &mut TestAppContext) {
    let (window, shell) = shell_on_chat("containers-try-again-keys", cx);
    let (there, worktree, project) = failed_on_buildbox(&shell, cx);
    press_prompt(window, cx);
    assert!(keyboard_in(window, PROMPT, cx), "typing in the chat's prompt");

    let at = shell.read_with(cx, |shell, _| shell.workspace.unit_of(&worktree));
    let (project_index, branch_index) = at.expect("fix-login's row");
    click(window, format!("sidebar-container-try-again-{project_index}-{branch_index}"), cx);
    let tried = Request::TryContainerAgain { project, worktree };
    until(cx, "worktrees.tryAgain asked of buildbox", |_| there.asked().contains(&tried));
    assert!(keyboard_in(window, PROMPT, cx), "still typing in the chat's prompt");
}

/// New Worktree's chat on a worktree in Cloud waits for its container, which may run minutes
/// later: then it opens where the person is while they've opened nothing in it, in the launcher's
/// place; else after what they opened meanwhile, which stays shown, as in CL-B-08 a terminal the
/// person typed in while the container was made again.
#[gpui_kit::test]
fn a_new_worktrees_chat_opens_once_its_container_runs_behind_what_the_person_opened(
    cx: &mut TestAppContext,
) {
    for opened in [false, true] {
        let (window, shell, _) = shell_on(&format!("containers-chat-{opened}"), cx);
        shell.update(cx, |shell, cx| {
            let unit = shell.workspace.branch_mut().expect("the checkout is selected");
            unit.container = Some(ContainerState::Working {
                step: ContainerStep::Install,
                pace: under_way(NOW),
            });
            if opened {
                unit.open(usize::MAX, Tab::Single(Pane::new(PaneKind::Editor)));
            }
            let made = unit.id.clone();
            shell.once_running(made, Opening::NewChat, cx);
        });
        let tabs = |cx: &mut TestAppContext| {
            shell.read_with(cx, |shell, _| {
                let unit = shell.workspace.branch().expect("the checkout is selected");
                let kinds: Vec<PaneKind> = unit.tabs().iter().map(|tab| tab.first().kind()).collect();
                let shown = unit.shown().map(|at| unit.tabs()[at].first().kind());
                (kinds, shown)
            })
        };
        assert!(!tabs(cx).0.contains(&PaneKind::Chat), "no chat while its container is made");

        shell.update(cx, |shell, cx| {
            if let Some(unit) = shell.workspace.branch_mut() {
                unit.container = Some(ContainerState::Running);
            }
            shell.open_chats_now_running(cx);
            cx.notify();
        });
        draw(window, cx);
        let (kinds, shown) = tabs(cx);
        if opened {
            assert_eq!(kinds, [PaneKind::Editor, PaneKind::Chat]);
            assert_eq!(shown, Some(PaneKind::Editor), "what the person opened stays shown");
        } else {
            assert_eq!(kinds, [PaneKind::Chat]);
            assert_eq!(shown, Some(PaneKind::Chat), "in the launcher's place");
        }
    }
}
