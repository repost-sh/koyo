//! What an agent asks of the person, and how it's answered, both ways. A request of a kind this
//! side doesn't know reads as one of a newer host's, which this side can't answer.

use std::collections::BTreeMap;

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::answer::Kind as AnswerKind;
use koyo_proto::chat::v1::request::Payload;
use koyo_proto::chat::v1::response::Kind as ResponseKind;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::json::{from_wire, to_wire};

use super::{Enum, said};
use crate::ids::{MessageId, RequestId, RunId, ThreadId, Time};
use crate::requests::{
    AllowSession, Answer, Approval, Question, QuestionOption, Questions, Request, RequestPayload,
    Response,
};

fn payload(payload: RequestPayload) -> Option<Payload> {
    Some(match payload {
        RequestPayload::Approval(approval) => Payload::Approval(pb::Approval {
            tool: approval.tool,
            family: approval.family.number(),
            title: approval.title,
            label: approval.label,
            detail: approval.detail,
            change: approval.change.map(|lines| pb::Lines { lines }),
            input: Some(to_wire(approval.input)),
            reason: approval.reason,
            allow_session: approval
                .allow_session
                .map(|allow| pb::AllowSession { label: allow.label }),
        }),
        RequestPayload::Question(questions) => Payload::Question(pb::Questions {
            questions: (questions.questions.into_iter())
                .map(|question| pb::Question {
                    id: question.id,
                    header: question.header,
                    question: question.text,
                    multi_select: question.multi_select,
                    options: (question.options.into_iter())
                        .map(|option| pb::QuestionOption {
                            label: option.label,
                            description: option.description,
                            preview: option.preview,
                        })
                        .collect(),
                })
                .collect(),
            live: questions.live,
        }),
        RequestPayload::Plan { markdown } => Payload::Plan(pb::ProposedPlan { markdown }),
        RequestPayload::Unknown => return None,
    })
}

fn of_payload(payload: Option<Payload>) -> Result<RequestPayload, Invalid> {
    Ok(match payload {
        Some(Payload::Approval(approval)) => RequestPayload::Approval(Box::new(Approval {
            tool: approval.tool,
            family: said(approval.family, "family")?,
            title: approval.title,
            label: approval.label,
            detail: approval.detail,
            change: approval.change.map(|change| change.lines),
            input: approval.input.map_or(serde_json::Value::Null, from_wire),
            reason: approval.reason,
            allow_session: approval
                .allow_session
                .map(|allow| AllowSession { label: allow.label }),
        })),
        Some(Payload::Question(questions)) => RequestPayload::Question(Questions {
            questions: (questions.questions.into_iter())
                .map(|question| Question {
                    id: question.id,
                    header: question.header,
                    text: question.question,
                    multi_select: question.multi_select,
                    options: (question.options.into_iter())
                        .map(|option| QuestionOption {
                            label: option.label,
                            description: option.description,
                            preview: option.preview,
                        })
                        .collect(),
                })
                .collect(),
            live: questions.live,
        }),
        Some(Payload::Plan(plan)) => RequestPayload::Plan {
            markdown: plan.markdown,
        },
        None => RequestPayload::Unknown,
    })
}

impl From<Response> for pb::Response {
    fn from(response: Response) -> Self {
        let kind = match response {
            Response::Approval { decision, message } => {
                ResponseKind::Approval(pb::ApprovalResponse {
                    decision: decision.number(),
                    message,
                })
            }
            Response::Question { answers } => ResponseKind::Question(pb::QuestionResponse {
                answers: (answers.into_iter())
                    .map(|(question, choices)| (question, pb::Choices { choices }))
                    .collect(),
            }),
            Response::Plan { decision } => ResponseKind::Plan(pb::PlanResponse {
                decision: decision.number(),
            }),
        };
        pb::Response { kind: Some(kind) }
    }
}

impl TryFrom<pb::Response> for Response {
    type Error = Invalid;

    fn try_from(wire: pb::Response) -> Result<Self, Invalid> {
        Ok(match required(wire.kind, "kind")? {
            ResponseKind::Approval(approval) => Response::Approval {
                decision: said(approval.decision, "decision")?,
                message: approval.message,
            },
            ResponseKind::Question(question) => Response::Question {
                answers: (question.answers.into_iter())
                    .map(|(question, choices)| (question, choices.choices))
                    .collect::<BTreeMap<_, _>>(),
            },
            ResponseKind::Plan(plan) => Response::Plan {
                decision: said(plan.decision, "decision")?,
            },
        })
    }
}

fn answer(answer: Answer) -> Option<pb::Answer> {
    let kind = match answer {
        Answer::Message { message_id } => AnswerKind::MessageId(message_id.0),
        Answer::Response(response) => AnswerKind::Response(response.into()),
        Answer::Unknown => return None,
    };
    Some(pb::Answer { kind: Some(kind) })
}

fn of_answer(wire: pb::Answer) -> Answer {
    match wire.kind {
        Some(AnswerKind::MessageId(id)) => Answer::Message {
            message_id: MessageId(id),
        },
        Some(AnswerKind::Response(response)) => {
            Response::try_from(response).map_or(Answer::Unknown, Answer::Response)
        }
        None => Answer::Unknown,
    }
}

impl From<Request> for pb::Request {
    fn from(request: Request) -> Self {
        pb::Request {
            id: request.id.0,
            thread_id: request.thread_id.0,
            run_id: request.run_id.0,
            status: request.status.number(),
            payload: payload(request.payload),
            answer: request.answer.and_then(answer),
            created_at: request.created_at.0,
            resolved_at: request.resolved_at.map(|time| time.0),
            seq: request.seq,
        }
    }
}

impl TryFrom<pb::Request> for Request {
    type Error = Invalid;

    fn try_from(wire: pb::Request) -> Result<Self, Invalid> {
        Ok(Request {
            id: RequestId(wire.id),
            thread_id: ThreadId(wire.thread_id),
            run_id: RunId(wire.run_id),
            status: said(wire.status, "status")?,
            payload: of_payload(wire.payload)?,
            answer: wire.answer.map(of_answer),
            created_at: Time(wire.created_at),
            resolved_at: wire.resolved_at.map(Time),
            seq: wire.seq,
        })
    }
}
