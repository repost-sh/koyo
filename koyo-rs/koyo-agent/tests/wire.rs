//! A chat's records on the host's wire (`proto/koyo/chat/v1`) and back, as the app reads what
//! the host sends: each kind of item, request, answer and turn reads as it was written, and a
//! kind from a newer host, which this build's wire has no case for, reads as unknown.

#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "support/records.rs"]
mod records;

use koyo_agent::ids::{MessageId, RequestId, ThreadId, Time};
use koyo_agent::methods::ThreadSnapshot;
use koyo_agent::model::{
    Attachment, Beside, Compaction, CompactionTrigger, Delivered, FailureKind, FileChange, Hunk,
    ItemBody, Notice, NoticeLevel, RequestRef, RunStatus, Stop, StoppedBy, SubagentUsage, Todo,
    TodoStatus, Todos, ToolFamily, Usage, UserMessage,
};
use koyo_agent::requests::{
    AllowSession, Answer, Approval, Decision, PlanDecision, Question, QuestionOption, Questions,
    RequestPayload, RequestStatus, Response,
};
use koyo_proto::chat::v1 as pb;
use records::{answer, item, reasoning, request, run, snapshot, subagent, tool_of};
use serde_json::json;

const AT: &str = "2026-11-03T10:00:00.000Z";

fn items() -> Vec<ItemBody> {
    let sent = UserMessage {
        message_id: MessageId("m1".into()),
        text: "Look at this.".into(),
        attachments: vec![Attachment {
            file: "a1.png".into(),
            name: "failure.png".into(),
            mime: "image/png".into(),
        }],
        delivered: Delivered::Steer,
    };
    let mut edit = tool_of(ToolFamily::Edit, "Edit src/main.rs");
    edit.input = json!({ "path": "src/main.rs", "lines": [1, 2.5, null], "replace": true });
    edit.output = Some("done".into());
    edit.exit_code = Some(-1);
    edit.patch = Some(vec![Hunk {
        old_start: 1,
        old_lines: 2,
        new_start: 1,
        new_lines: 3,
        lines: vec!["-a".into(), "+b".into(), "+c".into()],
    }]);
    edit.files = vec!["src/main.rs".into()];
    edit.server = Some("koyo".into());
    let mut helper = subagent("Find the failing test");
    helper.agent_type = Some("Explore".into());
    helper.summary = Some("It's the parser.".into());
    helper.thread_id = Some(ThreadId("t2".into()));
    helper.progress = Some("Reading".into());
    helper.usage = Some(SubagentUsage {
        tokens: 1200,
        tools: 3,
    });
    helper.started_at = Some(Time(AT.into()));
    vec![
        ItemBody::UserMessage(sent),
        answer("Here."),
        reasoning("Thinking it over."),
        ItemBody::Tool(edit),
        ItemBody::Todos(Todos {
            todos: vec![Todo {
                text: "Fix it".into(),
                status: TodoStatus::InProgress,
            }],
        }),
        ItemBody::Request(RequestRef {
            request_id: RequestId("q1".into()),
        }),
        ItemBody::Subagent(Box::new(helper)),
        ItemBody::Compaction(Compaction {
            trigger: CompactionTrigger::Auto,
            before: Some(180_000),
            after: None,
        }),
        ItemBody::Notice(Notice {
            level: NoticeLevel::Warning,
            text: "The model changed.".into(),
        }),
    ]
}

fn approval() -> RequestPayload {
    RequestPayload::Approval(Box::new(Approval {
        tool: "Bash".into(),
        family: ToolFamily::Command,
        title: "Run a command".into(),
        label: "Run cargo test".into(),
        detail: "cargo test".into(),
        change: Some(vec!["+x".into()]),
        input: json!({ "command": "cargo test" }),
        reason: Some("To see it fail.".into()),
        allow_session: Some(AllowSession {
            label: "Allow cargo for this chat".into(),
        }),
    }))
}

fn question() -> RequestPayload {
    RequestPayload::Question(Questions {
        questions: vec![Question {
            id: "q".into(),
            header: "Which".into(),
            text: "Which way?".into(),
            multi_select: true,
            options: vec![QuestionOption {
                label: "Left".into(),
                description: Some("The short way".into()),
                preview: None,
            }],
        }],
        live: true,
    })
}

/// A chat with every kind of item, of request and of answer, and turns that ended each way.
fn everything() -> ThreadSnapshot {
    let mut done = run("r1", RunStatus::Completed, 2);
    done.usage = Some(Usage {
        input_tokens: 10,
        output_tokens: 20,
        cache_read_tokens: 30,
        cache_creation_tokens: 40,
        cost_usd: Some(0.25),
        context_tokens: Some(5000),
        context_window: Some(200_000),
    });
    done.stop = Some(Stop {
        requested_at: Time(AT.into()),
        by: StoppedBy::Person,
        force: true,
    });
    done.files = vec![FileChange {
        path: "src/main.rs".into(),
        added: 2,
        removed: 1,
    }];
    let mut failed = run("r2", RunStatus::Failed, 3);
    failed.failure = Some(koyo_agent::model::Failure {
        kind: FailureKind::UsageLimit,
        message: "Out of usage.".into(),
        retry_at: Some(Time(AT.into())),
        action_url: Some("https://claude.ai/upgrade".into()),
    });
    let items = (items().into_iter().zip(1..))
        .map(|(body, at)| item(&format!("i{at}"), at, body, at))
        .collect();
    let mut chat = snapshot(9, vec![done, failed], items);
    chat.beside = Beside {
        subagents: 1,
        tasks: 2,
    };
    let mut approved = request("q1", RequestStatus::Answered);
    approved.payload = approval();
    approved.answer = Some(Answer::Response(Response::Approval {
        decision: Decision::AllowSession,
        message: Some("Go on.".into()),
    }));
    approved.resolved_at = Some(Time(AT.into()));
    let mut asked = request("q2", RequestStatus::Answered);
    asked.payload = question();
    asked.answer = Some(Answer::Response(Response::Question {
        answers: [("q".to_owned(), vec!["Left".to_owned()])].into(),
    }));
    let mut planned = request("q3", RequestStatus::Answered);
    planned.answer = Some(Answer::Message {
        message_id: MessageId("m2".into()),
    });
    let mut dismissed = request("q4", RequestStatus::Answered);
    dismissed.answer = Some(Answer::Response(Response::Plan {
        decision: PlanDecision::Dismiss,
    }));
    chat.requests = vec![
        approved,
        asked,
        planned,
        dismissed,
        request("q5", RequestStatus::Pending),
    ];
    chat
}

#[test]
fn a_chat_of_every_kind_of_record_reads_back_as_it_was_written() {
    let chat = everything();
    let wire = pb::ThreadSnapshot::from(chat.clone());
    assert_eq!(ThreadSnapshot::try_from(wire).unwrap(), chat);
}

#[test]
fn an_item_a_request_and_an_answer_of_a_kind_from_a_newer_host_read_as_unknown() {
    let chat = everything();
    let mut wire = pb::ThreadSnapshot::from(chat);
    let rows = wire.rows.as_mut().unwrap();
    rows.items[0].body = None;
    rows.requests[0].payload = None;
    rows.requests[1].answer.as_mut().unwrap().kind = None;
    let read = ThreadSnapshot::try_from(wire).unwrap();
    assert_eq!(read.items[0].body, ItemBody::Unknown);
    assert_eq!(read.requests[0].payload, RequestPayload::Unknown);
    assert_eq!(read.requests[1].answer, Some(Answer::Unknown));
    assert_eq!(read.items[1], everything().items[1]);
}
