//! The details card's progress: the plan the agent keeps of a chat's task, its phases opening on a
//! click, and what the card says while nothing runs the plan.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext, VisualTestContext, px};
use koyo_agent::ids::Time;
use koyo_agent::methods::ThreadSnapshot;
use koyo_agent::model::RunStatus;
use koyo_agent::progress::{Plan, PlanPhase, PlanStep, StepStatus};
use koyo_agent::requests::RequestStatus;

use super::super::view::ChatView;
use super::{AT, run};
use super::asks::request;
use super::drawing::{card_open, card_up, settled, shell_with_chat, shows};
use crate::budget::built_for;
use crate::settings::{self, DetailsItem};
use crate::test_support::{click, draw, in_front};

fn step(id: &str, status: StepStatus, detail: Option<&str>) -> PlanStep {
    PlanStep {
        id: id.into(),
        title: format!("Step {id} of the ledger fix"),
        detail: detail.map(Into::into),
        status,
        started_at: Some(Time(AT.into())),
        ended_at: None,
    }
}

fn phase(id: &str, status: StepStatus, steps: Vec<PlanStep>) -> PlanPhase {
    PlanPhase {
        step: PlanStep {
            title: format!("Phase {id} of the ledger fix"),
            detail: Some(format!("What phase {id} delivers.")),
            ..step(id, status, None)
        },
        steps,
    }
}

/// A plan one phase into its task: the second runs, the third waits its turn.
fn plan() -> Plan {
    use StepStatus::{Done, Pending, Running, Skipped};
    Plan {
        phases: vec![
            phase("1", Done, Vec::new()),
            phase(
                "2",
                Running,
                vec![
                    step("2.1", Done, None),
                    step("2.2", Running, Some("Two hundred runs pass.")),
                    step("2.3", Skipped, None),
                ],
            ),
            phase(
                "3",
                Pending,
                vec![step("3.1", Pending, None), step("3.2", Pending, None)],
            ),
        ],
        now: Some("running the suite".into()),
        started_at: Some(Time(AT.into())),
        updated_at: Time(AT.into()),
    }
}

/// A window showing a settled chat with `shown`'s plan, its card up as it comes.
fn card_with(
    name: &str,
    change: impl FnOnce(&mut ThreadSnapshot),
    cx: &mut TestAppContext,
) -> (AnyWindowHandle, Entity<ChatView>) {
    let mut shown = settled("0001");
    change(&mut shown);
    let (window, _, view, _) = shell_with_chat(name, shown, cx);
    card_up(window, cx);
    draw(window, cx);
    (window, view)
}

fn has_plan(shown: &mut ThreadSnapshot) {
    shown.thread.progress = Some(plan());
}

#[gpui_kit::test]
fn the_card_shows_a_chats_plan_and_nothing_of_one_it_has_none_of(cx: &mut TestAppContext) {
    let (window, _) = card_with("chat-progress-none", |_| {}, cx);
    assert!(!shows("chat-details-progress", window, cx), "no plan");

    let (window, _) = card_with("chat-progress-plan", has_plan, cx);
    assert!(shows("chat-details-progress", window, cx));
    for phase in [
        "chat-details-progress-1",
        "chat-details-progress-2",
        "chat-details-progress-3",
    ] {
        assert!(shows(phase, window, cx), "{phase} has its line");
    }
    assert!(
        shows("chat-details-progress-2.1", window, cx),
        "the running phase is open"
    );
    assert!(
        !shows("chat-details-progress-3.1", window, cx),
        "the pending one isn't"
    );
}

/// Progress comes under what's changed, open to its phases as on the phone; a click on its head, or
/// on its title, folds it to that head, and settings keep it so.
#[gpui_kit::test]
fn progress_comes_open_and_folds_on_a_click_which_is_kept(cx: &mut TestAppContext) {
    assert_eq!(DetailsItem::ALL.last(), Some(&DetailsItem::Progress), "last in its menu");
    let (window, _) = card_with("chat-progress-folds", has_plan, cx);
    let bounds = |what: &'static str, cx: &mut TestAppContext| {
        VisualTestContext::from_window(window, cx).debug_bounds(what)
    };
    let head = bounds("chat-details-progress", cx).expect("the plan's head shows");
    let changes = bounds("chat-details-changes", cx).expect("the changes show");
    assert!(changes.bottom() < head.top(), "{changes:?} over {head:?}");
    let phases = [
        "chat-details-progress-1",
        "chat-details-progress-2.1",
        "chat-details-progress-paused",
    ];
    for phase in phases {
        assert!(shows(phase, window, cx), "{phase} shows as the card comes");
    }

    click(window, "chat-details-progress", cx);
    for phase in phases {
        assert!(!shows(phase, window, cx), "{phase} is folded away");
    }
    assert!(shows("chat-details-progress", window, cx), "to its head");
    let kept = cx.update(|cx| settings::get(cx).chat_details.progress_open);
    assert!(!kept, "settings keep it folded");
    cx.simulate_keystrokes(window, "cmd-shift-b");
    draw(window, cx);
    cx.simulate_keystrokes(window, "cmd-shift-b");
    draw(window, cx);
    assert!(!shows("chat-details-progress-1", window, cx), "folded as the card comes up again");

    click(window, "chat-details-progress-title", cx);
    assert!(shows("chat-details-progress-1", window, cx), "its title opens it again");
}

/// What goes beside a title that wraps is level with its first line, not its last.
#[gpui_kit::test]
fn a_phases_count_is_level_with_the_first_line_of_its_title(cx: &mut TestAppContext) {
    let (window, _) = card_with(
        "chat-progress-level",
        |shown| {
            has_plan(shown);
            let plan = shown.thread.progress.as_mut().expect("the plan");
            let title = "Reproduce the flaky ledger test with the seed it failed on";
            plan.phases[1].step.title = title.into();
        },
        cx,
    );
    let mut drawn = VisualTestContext::from_window(window, cx);
    let line = drawn.debug_bounds("chat-details-progress-2").expect("the phase shows");
    let took = drawn.debug_bounds("chat-details-progress-2-took").expect("its count shows");
    assert!(line.size.height > px(60.), "its title wraps: {line:?}");
    assert!(took.bottom() < line.center().y, "{took:?} in {line:?}");
}

/// The spinner of a step at work turns in a view of its own: a beat builds that view more than it
/// does with the plan folded away, and not the card round it.
#[gpui_kit::test]
fn a_step_at_work_builds_its_spinner_alone_at_each_beat(cx: &mut TestAppContext) {
    let second = Duration::from_secs(1);
    let (window, _) = card_with(
        "chat-progress-beat",
        |shown| {
            has_plan(shown);
            let plan = shown.thread.progress.as_mut().expect("the plan");
            plan.phases.truncate(2);
            plan.phases[1].steps.clear();
            shown.runs.push(run("r2", RunStatus::Running, "Go on.", 4));
        },
        cx,
    );
    in_front(window, true, cx);
    let built = |open, cx: &mut TestAppContext| {
        cx.update(|cx| {
            settings::update(cx, |settings| settings.chat_details.progress_open = open);
        });
        built_for(window, cx, second);
        built_for(window, cx, second)
    };
    let (folded, open) = (built(false, cx), built(true, cx));
    assert_eq!((open.shell, open.frames), (folded.shell, folded.frames));
    assert_eq!(open.views - folded.views, 30, "a view at each beat: {open:?}, folded {folded:?}");
}

/// A plan whose every phase is skipped has no share to say: its head says its count alone.
#[gpui_kit::test]
fn a_plan_with_no_phase_that_counts_still_has_its_head(cx: &mut TestAppContext) {
    let (window, _) = card_with(
        "chat-progress-skipped",
        |shown| {
            let skipped = vec![phase("1", StepStatus::Skipped, Vec::new())];
            shown.thread.progress = Some(Plan { phases: skipped, ..plan() });
        },
        cx,
    );
    assert!(shows("chat-details-progress", window, cx));
    assert!(shows("chat-details-progress-1", window, cx));
}

#[gpui_kit::test]
fn a_click_opens_a_phase_to_its_sub_steps_and_closes_one_again(cx: &mut TestAppContext) {
    let (window, _) = card_with("chat-progress-click", has_plan, cx);
    click(window, "chat-details-progress-3", cx);
    assert!(shows("chat-details-progress-3.1", window, cx));
    assert!(shows("chat-details-progress-3.2", window, cx));

    click(window, "chat-details-progress-2", cx);
    assert!(
        !shows("chat-details-progress-2.1", window, cx),
        "a person's click holds over the running phase's opening"
    );
    draw(window, cx);
    assert!(
        shows("chat-details-progress-3.1", window, cx),
        "what's opened stays so"
    );
}

#[gpui_kit::test]
fn progress_turned_off_takes_the_plan_off_the_card(cx: &mut TestAppContext) {
    let (window, _) = card_with("chat-progress-off", has_plan, cx);
    cx.update(|cx| settings::update(cx, |settings| settings.chat_progress = false));
    draw(window, cx);
    assert!(!shows("chat-details-progress", window, cx));

    cx.update(|cx| settings::update(cx, |settings| settings.chat_progress = true));
    draw(window, cx);
    assert!(shows("chat-details-progress", window, cx), "on again");
    cx.update(|cx| {
        settings::update(cx, |settings| {
            settings.chat_details.flip(DetailsItem::Progress);
        });
    });
    draw(window, cx);
    assert!(
        !shows("chat-details-progress", window, cx),
        "taken off the card"
    );
}

/// A plan left with a step running when its turn ended reads as live work, which it isn't.
#[gpui_kit::test]
fn a_plan_nothing_runs_says_why(cx: &mut TestAppContext) {
    let (window, _) = card_with("chat-progress-paused", has_plan, cx);
    assert!(shows("chat-details-progress-paused", window, cx));
    assert!(!shows("chat-details-progress-now", window, cx));

    let (window, _) = card_with(
        "chat-progress-asking",
        |shown| {
            has_plan(shown);
            shown.requests = vec![request("q", RequestStatus::Pending, false, 9)];
        },
        cx,
    );
    assert!(shows("chat-details-progress-waiting", window, cx));
    assert!(!shows("chat-details-progress-paused", window, cx));

    let (window, _) = card_with(
        "chat-progress-working",
        |shown| {
            has_plan(shown);
            shown.beside.tasks = 1;
        },
        cx,
    );
    assert!(shows("chat-details-progress-now", window, cx));
    assert!(!shows("chat-details-progress-paused", window, cx));
}

#[gpui_kit::test]
fn the_cards_controls_say_how_far_the_plan_has_come_while_it_is_down(cx: &mut TestAppContext) {
    let (window, _) = card_with("chat-progress-pill", has_plan, cx);
    assert!(!shows("chat-details-share", window, cx), "the card says it");

    cx.simulate_keystrokes(window, "cmd-shift-b");
    draw(window, cx);
    assert!(!card_open(cx));
    assert!(shows("chat-details-share", window, cx));

    click(window, "chat-details-share", cx);
    assert!(card_open(cx), "it brings the card up");
}
