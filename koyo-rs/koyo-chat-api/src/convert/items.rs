//! A chat's timeline rows, both ways. A row of a kind this side doesn't know reads as one of a
//! newer host's.

use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::item::Body;
use koyo_rpc::call::Invalid;
use koyo_rpc::json::{from_wire, to_wire};

use super::{Enum, said};
use crate::ids::{ItemId, MessageId, RequestId, RunId, ThreadId, Time};
use crate::model::{
    Compaction, Hunk, Item, ItemBody, Notice, RequestRef, Subagent, SubagentUsage, Text, Todo,
    Todos, Tool, UserMessage,
};

fn hunk(hunk: Hunk) -> pb::Hunk {
    pb::Hunk {
        old_start: hunk.old_start,
        old_lines: hunk.old_lines,
        new_start: hunk.new_start,
        new_lines: hunk.new_lines,
        lines: hunk.lines,
    }
}

fn of_hunk(wire: pb::Hunk) -> Hunk {
    Hunk {
        old_start: wire.old_start,
        old_lines: wire.old_lines,
        new_start: wire.new_start,
        new_lines: wire.new_lines,
        lines: wire.lines,
    }
}

fn text(text: Text) -> pb::Text {
    pb::Text {
        text: text.text,
        images: text.images.into_iter().map(Into::into).collect(),
    }
}

fn of_text(wire: pb::Text) -> Text {
    Text {
        text: wire.text,
        images: wire.images.into_iter().map(Into::into).collect(),
    }
}

fn body(body: ItemBody) -> Option<Body> {
    Some(match body {
        ItemBody::UserMessage(message) => Body::UserMessage(pb::UserMessage {
            message_id: message.message_id.0,
            text: message.text,
            attachments: message.attachments.into_iter().map(Into::into).collect(),
            delivered: message.delivered.number(),
        }),
        ItemBody::AssistantText(text) => Body::AssistantText(self::text(text)),
        ItemBody::Reasoning(text) => Body::Reasoning(self::text(text)),
        ItemBody::Tool(tool) => Body::Tool(pb::Tool {
            name: tool.name,
            family: tool.family.number(),
            label: tool.label,
            input: Some(to_wire(tool.input)),
            output: tool.output,
            exit_code: tool.exit_code,
            patch: tool.patch.map(|hunks| pb::Patch {
                hunks: hunks.into_iter().map(hunk).collect(),
            }),
            files: tool.files,
            server: tool.server,
            images: tool.images.into_iter().map(Into::into).collect(),
        }),
        ItemBody::Todos(todos) => Body::Todos(pb::Todos {
            todos: (todos.todos.into_iter())
                .map(|todo| pb::Todo {
                    text: todo.text,
                    status: todo.status.number(),
                })
                .collect(),
        }),
        ItemBody::Request(asked) => Body::Request(pb::RequestRef {
            request_id: asked.request_id.0,
        }),
        ItemBody::Subagent(subagent) => Body::Subagent(pb::Subagent {
            description: subagent.description,
            agent_type: subagent.agent_type,
            summary: subagent.summary,
            thread_id: subagent.thread_id.map(|id| id.0),
            progress: subagent.progress,
            usage: subagent.usage.map(|usage| pb::SubagentUsage {
                tokens: usage.tokens,
                tools: usage.tools,
            }),
            started_at: subagent.started_at.map(|time| time.0),
            ended_at: subagent.ended_at.map(|time| time.0),
        }),
        ItemBody::Compaction(compaction) => Body::Compaction(pb::Compaction {
            trigger: compaction.trigger.number(),
            before: compaction.before,
            after: compaction.after,
        }),
        ItemBody::Notice(notice) => Body::Notice(pb::Notice {
            level: notice.level.number(),
            text: notice.text,
        }),
        ItemBody::Unknown => return None,
    })
}

fn of_body(body: Option<Body>) -> Result<ItemBody, Invalid> {
    Ok(match body {
        Some(Body::UserMessage(message)) => ItemBody::UserMessage(UserMessage {
            message_id: MessageId(message.message_id),
            text: message.text,
            attachments: message.attachments.into_iter().map(Into::into).collect(),
            delivered: said(message.delivered, "delivered")?,
        }),
        Some(Body::AssistantText(text)) => ItemBody::AssistantText(of_text(text)),
        Some(Body::Reasoning(text)) => ItemBody::Reasoning(of_text(text)),
        Some(Body::Tool(tool)) => ItemBody::Tool(Tool {
            name: tool.name,
            family: said(tool.family, "family")?,
            label: tool.label,
            input: tool.input.map_or(serde_json::Value::Null, from_wire),
            output: tool.output,
            exit_code: tool.exit_code,
            patch: tool
                .patch
                .map(|patch| patch.hunks.into_iter().map(of_hunk).collect()),
            files: tool.files,
            server: tool.server,
            images: tool.images.into_iter().map(Into::into).collect(),
        }),
        Some(Body::Todos(todos)) => ItemBody::Todos(Todos {
            todos: (todos.todos.into_iter())
                .map(|todo| {
                    Ok(Todo {
                        text: todo.text,
                        status: said(todo.status, "status")?,
                    })
                })
                .collect::<Result<_, Invalid>>()?,
        }),
        Some(Body::Request(asked)) => ItemBody::Request(RequestRef {
            request_id: RequestId(asked.request_id),
        }),
        Some(Body::Subagent(subagent)) => ItemBody::Subagent(Box::new(Subagent {
            description: subagent.description,
            agent_type: subagent.agent_type,
            summary: subagent.summary,
            thread_id: subagent.thread_id.map(ThreadId),
            progress: subagent.progress,
            usage: subagent.usage.map(|usage| SubagentUsage {
                tokens: usage.tokens,
                tools: usage.tools,
            }),
            started_at: subagent.started_at.map(Time),
            ended_at: subagent.ended_at.map(Time),
        })),
        Some(Body::Compaction(compaction)) => ItemBody::Compaction(Compaction {
            trigger: said(compaction.trigger, "trigger")?,
            before: compaction.before,
            after: compaction.after,
        }),
        Some(Body::Notice(notice)) => ItemBody::Notice(Notice {
            level: said(notice.level, "level")?,
            text: notice.text,
        }),
        None => ItemBody::Unknown,
    })
}

impl From<Item> for pb::Item {
    fn from(item: Item) -> Self {
        pb::Item {
            id: item.id.0,
            thread_id: item.thread_id.0,
            run_id: item.run_id.0,
            ordinal: item.ordinal,
            status: item.status.number(),
            seq: item.seq,
            at: item.at.map(|time| time.0),
            body: body(item.body),
        }
    }
}

impl TryFrom<pb::Item> for Item {
    type Error = Invalid;

    fn try_from(wire: pb::Item) -> Result<Self, Invalid> {
        Ok(Item {
            id: ItemId(wire.id),
            thread_id: ThreadId(wire.thread_id),
            run_id: RunId(wire.run_id),
            ordinal: wire.ordinal,
            status: said(wire.status, "status")?,
            seq: wire.seq,
            at: wire.at.map(Time),
            body: of_body(wire.body)?,
        })
    }
}
