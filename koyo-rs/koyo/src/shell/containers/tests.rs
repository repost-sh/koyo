//! A worktree in a container on a server as the window offers it (`docs/cloud.md` 6.1): what its
//! row says as its container is made, runs or failed, what **Try Again** and **Restart
//! Container** ask of the server, and that a press on **Try Again** leaves the keyboard where it
//! was.

use std::path::PathBuf;

use gpui_kit::{AppContext as _, Entity, TestAppContext};
use koyo_gateway_control::{DeviceId, System};
use koyo_workspace_control::{
    ContainerFailure, ContainerState, ContainerStep, Environment, Head, Listing, Pace, ProjectPart,
    Save, WorktreeId, Written,
};

use super::row::said;
use super::{Opening, RestartContainer, TryContainerAgain};
use crate::hosts::over_pipes;
use crate::checklist::{Line, Mark};
use crate::hosts::{self, Member, Pool};
use crate::model::{BranchUnit, Content, Pane, PaneKind, Tab};
use crate::place::{HostId, Seat};
use crate::right_panel::environment::{self, Setup};
use crate::shell::Shell;
use crate::test_support::{
    PROMPT, click, draw, drawn, keyboard_in, press_prompt, shell_on, shell_on_chat, under_way,
};
use crate::workspace_service::stand_in::{
    Answers, Call, StandIn, checkout, keeping, main_checkout, until,
};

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
    let failed = |step, part, detail: &str| {
        let detail = detail.to_owned();
        let failure = ContainerFailure::Project { part, detail };
        Some(ContainerState::Failed { step, failure })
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
        row(failed(ContainerStep::Install, ProjectPart::Install, "install exited with 1")),
        said(Mark::Failed, "Couldn't install dependencies")
    );
    assert_eq!(
        row(failed(ContainerStep::Environment, ProjectPart::Install, "install exited with 1")),
        said(Mark::Failed, "Couldn't install dependencies"),
        "install failed as the environment was built"
    );
    assert_eq!(
        row(failed(ContainerStep::Start, ProjectPart::Start, "start exited with 1")),
        said(Mark::Failed, "Couldn't start: start exited with 1."),
        "a later start that failed"
    );
}

#[test]
fn the_step_under_way_says_how_long_it_s_taken_and_what_s_left() {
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

/// A step's line keeps its height while its time counts, at the sidebar's width as Koyo starts:
/// the time and what's left go on a line of their own under the step's words, however long they
/// are, where in CL-B-03 "22s" dropped under "Building the environment" and "27s" came back
/// beside it.
#[gpui_kit::test]
fn a_steps_line_keeps_its_height_while_its_time_counts(cx: &mut TestAppContext) {
    let (window, shell, root) = shell_on("containers-line-height", cx);
    let at = shell.read_with(cx, |shell, cx| {
        shell.shared.read(cx).workspace.unit_at(&Seat::here(&root))
    });
    let (project, branch) = at.expect("the checkout's row");
    let height = |step, pace, cx: &mut TestAppContext| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            shell.shared.update(cx, |shared, cx| {
                let unit = shared.workspace.branch_mut(by).expect("the checkout is selected");
                unit.container = Some(ContainerState::Working { step, pace });
                cx.notify();
            });
        });
        let line = drawn(window, format!("sidebar-container-{project}-{branch}"), cx);
        line.expect("the step's line").size.height
    };
    let now = Pace::now();
    for step in [
        ContainerStep::Environment,
        ContainerStep::Container,
        ContainerStep::Install,
        ContainerStep::Services,
        ContainerStep::Start,
    ] {
        let first = height(step, under_way(now - 1), cx);
        for took in (2..=12).chain(55..=75).chain([599, 600, 3_599, 3_600]) {
            let pace = under_way(now - took);
            assert_eq!(height(step, pace, cx), first, "{step:?}, {took}s in");
            let left = Pace {
                takes: Some(180),
                after: Some(150),
                ..pace
            };
            assert_eq!(height(step, left, cx), first, "{step:?}, {took}s in, with what's left");
        }
    }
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
            failure: ContainerFailure::Project {
                part: ProjectPart::Install,
                detail: "install exited with 1".into(),
            },
        }),
        ..checkout(&made, Head::Branch("fix-login".into()), false)
    };
    let worktree = fix.id.clone();
    let listed = Listing {
        worktrees: vec![main_checkout(&project), fix],
        user: None,
    };
    let (there, connect) = StandIn::serve(Answers {
        worktrees: Some(Box::new(move |_| Ok(listed.clone()))),
        try_container_again: Some(Box::new(|_| Ok(()))),
        restart_container: Some(Box::new(|_| Ok(()))),
        ..keeping(&[&project])
    });
    let member = Member {
        system: System::Linux,
        workspace: over_pipes(connect),
        ..Member::unreachable(BUILDBOX, "buildbox")
    };
    cx.update(|cx| hosts::follow_pool(cx, Some(Pool::On { this: (THIS, "Mac".to_owned()), members: vec![member] })));
    let listed = |cx: &mut TestAppContext| {
        shell.read_with(cx, |shell, cx| shell.shared.read(cx).workspace.unit_of(&worktree).is_some())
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
    let tried = Call::TryContainerAgain {
        project: project.clone(),
        worktree: worktree.clone(),
    };
    until(cx, "worktrees.tryAgain asked of buildbox", |_| there.asked().contains(&tried));

    dispatch(Box::new(RestartContainer(worktree.clone())), cx);
    let restarted = Call::RestartContainer { project, worktree };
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

    let at = shell.read_with(cx, |shell, cx| shell.shared.read(cx).workspace.unit_of(&worktree));
    let (project_index, branch_index) = at.expect("fix-login's row");
    click(window, format!("sidebar-container-try-again-{project_index}-{branch_index}"), cx);
    let tried = Call::TryContainerAgain { project, worktree };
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
        let by = shell.read_with(cx, |shell, _| shell.win);
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                let unit = shared.workspace.branch_mut(by).expect("the checkout is selected");
                unit.container = Some(ContainerState::Working {
                    step: ContainerStep::Install,
                    pace: under_way(NOW),
                });
                if opened {
                    unit.open(by, usize::MAX, Tab::Single(Pane::of(Content::Editor(None))));
                }
                let made = unit.id.clone();
                shared.once_running(made, Opening::NewChat(by), cx);
            });
        });
        let tabs = |cx: &mut TestAppContext| {
            shell.read_with(cx, |shell, cx| {
                let workspace = &shell.shared.read(cx).workspace;
                let unit = workspace.branch(by).expect("the checkout is selected");
                let kinds: Vec<PaneKind> = unit.tabs().iter().map(|tab| tab.first().kind()).collect();
                let shown = unit.shown(by).map(|at| unit.tabs()[at].first().kind());
                (kinds, shown)
            })
        };
        assert!(!tabs(cx).0.contains(&PaneKind::Chat), "no chat while its container is made");

        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, |shared, cx| {
                if let Some(unit) = shared.workspace.branch_mut(by) {
                    unit.container = Some(ContainerState::Running);
                }
                shared.open_chats_now_running(cx);
                cx.notify();
            });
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
