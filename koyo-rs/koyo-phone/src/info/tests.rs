use koyo_chat_api::ids::{ItemId, RunId, ThreadId, Time};
use koyo_chat_api::methods::ThreadSnapshot;
use koyo_chat_api::model::{
    Beside, Item, ItemBody, ItemStatus, Subagent, Thread, TitleSource,
};
use koyo_chat_api::progress::{Plan, PlanPhase, PlanStep, StepStatus, Timed};
use koyo_chat_api::replica::Replica;

use super::{Context, Doubted, Info, Note, NoteKind};

fn at(time: &str) -> Time {
    Time(format!("2026-12-17T{time}.000Z"))
}

fn step(id: &str, status: StepStatus, started: Option<&str>, ended: Option<&str>) -> PlanStep {
    PlanStep {
        id: id.into(),
        title: format!("Step {id}"),
        detail: None,
        status,
        started_at: started.map(at),
        ended_at: ended.map(at),
    }
}

/// A plan with a phase done and one under way, one of its two sub-steps done.
fn plan() -> Plan {
    Plan {
        phases: vec![
            PlanPhase {
                step: step("1", StepStatus::Done, Some("18:00:00"), Some("18:05:00")),
                steps: Vec::new(),
            },
            PlanPhase {
                step: step("2", StepStatus::Running, Some("18:05:00"), None),
                steps: vec![
                    step("2.1", StepStatus::Done, Some("18:05:00"), Some("18:06:00")),
                    step("2.2", StepStatus::Pending, None, None),
                ],
            },
        ],
        now: Some("Writing the tests".into()),
        started_at: Some(at("18:00:00")),
        updated_at: at("18:06:00"),
    }
}

fn replica(progress: Option<Plan>, items: Vec<Item>, beside: Beside) -> Replica {
    Replica::new(ThreadSnapshot {
        thread: Thread {
            id: ThreadId("t1".into()),
            cwd: "/src/app".into(),
            title: "Title".into(),
            title_source: TitleSource::Seed,
            provider: "claude".into(),
            model: None,
            effort: None,
            fast: false,
            permission: None,
            plan: false,
            context_window: None,
            session_id: None,
            resume_at: None,
            files_settled_at: None,
            queue_held: false,
            tab_open: true,
            parent: None,
            progress,
            folders: Vec::new(),
            arrival: None,
            brief: None,
            swarm: None,
            artifacts: Vec::new(),
            additional_directories: Vec::new(),
            agent: None,
            orchestrator: None,
            created_at: at("18:00:00"),
            updated_at: at("18:00:00"),
            read_at: None,
            seq: 1,
        },
        beside,
        runs: Vec::new(),
        items,
        requests: Vec::new(),
    })
}

fn working() -> Beside {
    Beside {
        subagents: 1,
        tasks: 0,
    }
}

#[test]
fn a_plan_under_way_says_how_far_it_has_come_and_what_its_agent_is_at() {
    let info = Info::of(&replica(Some(plan()), Vec::new(), working()));
    let progress = info.progress.unwrap();
    assert_eq!(progress.percent.as_deref(), Some("75%"));
    assert_eq!(progress.count, "1 of 2");
    let now = Note {
        kind: NoteKind::Now,
        says: "Now: Writing the tests".into(),
    };
    assert_eq!(progress.note, Some(now));
    let doubted = Doubted {
        at: at("18:16:00"),
        updated: at("18:06:00"),
    };
    assert_eq!(progress.doubted, Some(doubted));
    let under_way = Timed {
        from: at("18:00:00"),
        until: None,
    };
    assert_eq!(progress.timed, Some(under_way));
    let counts: Vec<_> = (progress.phases.iter()).map(|phase| phase.count.as_deref()).collect();
    assert_eq!(counts, [None, Some("1/2")]);
}

#[test]
fn a_plan_left_open_by_a_chat_at_rest_is_paused_and_not_doubted() {
    let info = Info::of(&replica(Some(plan()), Vec::new(), Beside::default()));
    let progress = info.progress.unwrap();
    assert_eq!(progress.note.map(|note| note.kind), Some(NoteKind::Paused));
    assert_eq!(progress.doubted, None);
}

#[test]
fn a_subagent_is_listed_with_how_it_does_and_since_when() {
    let agent = |(id, ordinal): (&str, u64), status, ended: Option<&str>| Item {
        id: ItemId(id.into()),
        thread_id: ThreadId("t1".into()),
        run_id: RunId("r1".into()),
        ordinal,
        status,
        body: ItemBody::Subagent(Box::new(Subagent {
            description: "Review the diff".into(),
            agent_type: None,
            summary: None,
            thread_id: None,
            progress: None,
            usage: None,
            started_at: Some(at("18:00:00")),
            ended_at: ended.map(at),
        })),
        seq: 1,
        at: None,
    };
    let items = vec![
        agent(("a", 1), ItemStatus::Running, None),
        agent(("b", 2), ItemStatus::Failed, Some("18:01:00")),
    ];
    let info = Info::of(&replica(None, items, working()));
    let shown: Vec<_> = (info.subagents.iter())
        .map(|agent| (agent.says.as_str(), agent.working, agent.failed))
        .collect();
    assert_eq!(shown, [("Running", true, false), ("Failed", false, true)]);
    let ended = info.subagents[1].timed.clone().and_then(|timed| timed.until);
    assert_eq!(ended, Some(at("18:01:00")));
    assert_eq!(info.progress, None);
}

#[test]
fn a_conversation_nearly_full_says_so() {
    let context = Context::of(184_000, 200_000);
    assert_eq!(context.says, "92 % · 184k of 200k");
    assert!(context.nearly_full);
    assert!(!Context::of(84_000, 200_000).nearly_full);
}
