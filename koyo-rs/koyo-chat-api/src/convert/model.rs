//! A chat, its turns and what they're made of, both ways.

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use super::{Enum, number, said};
use crate::ids::{ItemId, MessageId, RunId, ThreadId, Time};
use crate::methods::{Rows, ThreadSnapshot};
use crate::model::Failure as RunFailure;
use crate::model::{
    Attachment, Beside, FileChange, Prompt, Run, Stop, Thread, ThreadParent, Usage,
};
use crate::moves::{Arrival, Place};
use crate::progress::{Plan, PlanPhase, PlanStep};
use crate::swarm::{Artifact, Orchestrator, Swarm};

fn time(time: Option<Time>) -> Option<String> {
    time.map(|time| time.0)
}

fn of_time(time: Option<String>) -> Option<Time> {
    time.map(Time)
}

impl From<Thread> for pb::Thread {
    fn from(thread: Thread) -> Self {
        pb::Thread {
            id: thread.id.0,
            cwd: thread.cwd,
            title: thread.title,
            title_source: thread.title_source.number(),
            provider: thread.provider,
            model: thread.model,
            effort: number(thread.effort),
            fast: thread.fast,
            permission: number(thread.permission),
            plan: thread.plan,
            context_window: thread.context_window,
            session_id: thread.session_id,
            resume_at: thread.resume_at,
            files_settled_at: thread.files_settled_at,
            queue_held: thread.queue_held,
            tab_open: thread.tab_open,
            parent: thread.parent.map(|parent| pb::ThreadParent {
                thread_id: parent.thread_id.0,
                item_id: parent.item_id.0,
            }),
            progress: thread.progress.map(Into::into),
            folders: thread.folders,
            arrival: thread.arrival.map(Into::into),
            brief: number(thread.brief),
            swarm: thread.swarm.map(Into::into),
            artifacts: thread.artifacts.into_iter().map(Into::into).collect(),
            additional_directories: thread.additional_directories,
            agent: thread.agent,
            orchestrator: thread.orchestrator.map(Into::into),
            created_at: thread.created_at.0,
            updated_at: thread.updated_at.0,
            read_at: time(thread.read_at),
            seq: thread.seq,
        }
    }
}

impl TryFrom<pb::Thread> for Thread {
    type Error = Invalid;

    fn try_from(wire: pb::Thread) -> Result<Self, Invalid> {
        Ok(Thread {
            id: ThreadId(wire.id),
            cwd: wire.cwd,
            title: wire.title,
            title_source: said(wire.title_source, "title_source")?,
            provider: wire.provider,
            model: wire.model,
            effort: Enum::of(wire.effort)?,
            fast: wire.fast,
            permission: Enum::of(wire.permission)?,
            plan: wire.plan,
            context_window: wire.context_window,
            session_id: wire.session_id,
            resume_at: wire.resume_at,
            files_settled_at: wire.files_settled_at,
            queue_held: wire.queue_held,
            tab_open: wire.tab_open,
            parent: wire.parent.map(|parent| {
                Box::new(ThreadParent {
                    thread_id: ThreadId(parent.thread_id),
                    item_id: ItemId(parent.item_id),
                })
            }),
            progress: wire.progress.map(Plan::try_from).transpose()?,
            folders: wire.folders,
            arrival: wire.arrival.map(Arrival::try_from).transpose()?,
            brief: Enum::of(wire.brief)?,
            swarm: wire.swarm.map(Swarm::try_from).transpose()?,
            artifacts: wire.artifacts.into_iter().map(Artifact::from).collect(),
            additional_directories: wire.additional_directories,
            agent: wire.agent,
            orchestrator: wire.orchestrator.map(Orchestrator::try_from).transpose()?,
            created_at: Time(wire.created_at),
            updated_at: Time(wire.updated_at),
            read_at: of_time(wire.read_at),
            seq: wire.seq,
        })
    }
}

impl From<PlanStep> for pb::PlanStep {
    fn from(step: PlanStep) -> Self {
        pb::PlanStep {
            id: step.id,
            title: step.title,
            detail: step.detail,
            status: step.status.number(),
            started_at: time(step.started_at),
            ended_at: time(step.ended_at),
        }
    }
}

impl TryFrom<pb::PlanStep> for PlanStep {
    type Error = Invalid;

    fn try_from(wire: pb::PlanStep) -> Result<Self, Invalid> {
        Ok(PlanStep {
            id: wire.id,
            title: wire.title,
            detail: wire.detail,
            status: said(wire.status, "status")?,
            started_at: of_time(wire.started_at),
            ended_at: of_time(wire.ended_at),
        })
    }
}

impl From<Plan> for pb::Plan {
    fn from(plan: Plan) -> Self {
        pb::Plan {
            phases: (plan.phases.into_iter())
                .map(|phase| pb::PlanPhase {
                    step: Some(phase.step.into()),
                    steps: phase.steps.into_iter().map(Into::into).collect(),
                })
                .collect(),
            now: plan.now,
            started_at: time(plan.started_at),
            updated_at: plan.updated_at.0,
        }
    }
}

impl TryFrom<pb::Plan> for Plan {
    type Error = Invalid;

    fn try_from(wire: pb::Plan) -> Result<Self, Invalid> {
        let phase = |phase: pb::PlanPhase| -> Result<PlanPhase, Invalid> {
            Ok(PlanPhase {
                step: required(phase.step, "step")?.try_into()?,
                steps: phase
                    .steps
                    .into_iter()
                    .map(PlanStep::try_from)
                    .collect::<Result<_, _>>()?,
            })
        };
        Ok(Plan {
            phases: wire
                .phases
                .into_iter()
                .map(phase)
                .collect::<Result<_, _>>()?,
            now: wire.now,
            started_at: of_time(wire.started_at),
            updated_at: Time(wire.updated_at),
        })
    }
}

impl From<Place> for pb::Place {
    fn from(place: Place) -> Self {
        pb::Place {
            host: place.host,
            system: place.system,
            folder: place.folder,
        }
    }
}

impl From<pb::Place> for Place {
    fn from(wire: pb::Place) -> Self {
        Place {
            host: wire.host,
            system: wire.system,
            folder: wire.folder,
        }
    }
}

impl From<Arrival> for pb::Arrival {
    fn from(arrival: Arrival) -> Self {
        pb::Arrival {
            from: Some(arrival.from.into()),
            to: Some(arrival.to.into()),
            files: arrival.files,
        }
    }
}

impl TryFrom<pb::Arrival> for Arrival {
    type Error = Invalid;

    fn try_from(wire: pb::Arrival) -> Result<Self, Invalid> {
        Ok(Arrival {
            from: required(wire.from, "from")?.into(),
            to: required(wire.to, "to")?.into(),
            files: wire.files,
        })
    }
}

impl From<Attachment> for pb::Attachment {
    fn from(attachment: Attachment) -> Self {
        pb::Attachment {
            file: attachment.file,
            name: attachment.name,
            mime: attachment.mime,
            sources: attachment.sources,
            kept_at: attachment.kept_at.map(|at| at.0),
            title: attachment.title,
        }
    }
}

impl From<pb::Attachment> for Attachment {
    fn from(wire: pb::Attachment) -> Self {
        Attachment {
            file: wire.file,
            name: wire.name,
            mime: wire.mime,
            sources: wire.sources,
            kept_at: wire.kept_at.map(Time),
            title: wire.title,
        }
    }
}

impl From<Prompt> for pb::Prompt {
    fn from(prompt: Prompt) -> Self {
        pb::Prompt {
            message_id: prompt.message_id.0,
            text: prompt.text,
            attachments: prompt.attachments.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<pb::Prompt> for Prompt {
    fn from(wire: pb::Prompt) -> Self {
        Prompt {
            message_id: MessageId(wire.message_id),
            text: wire.text,
            attachments: wire.attachments.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Beside> for pb::Beside {
    fn from(beside: Beside) -> Self {
        pb::Beside {
            subagents: beside.subagents,
            tasks: beside.tasks,
        }
    }
}

impl From<pb::Beside> for Beside {
    fn from(wire: pb::Beside) -> Self {
        Beside {
            subagents: wire.subagents,
            tasks: wire.tasks,
        }
    }
}

/// What a turn used, as the wire says it.
fn usage(usage: &Usage) -> pb::Usage {
    pb::Usage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cache_creation_tokens: usage.cache_creation_tokens,
        cost_usd: usage.cost_usd,
        context_tokens: usage.context_tokens,
        context_window: usage.context_window,
    }
}

fn of_usage(wire: pb::Usage) -> Usage {
    Usage {
        input_tokens: wire.input_tokens,
        output_tokens: wire.output_tokens,
        cache_read_tokens: wire.cache_read_tokens,
        cache_creation_tokens: wire.cache_creation_tokens,
        cost_usd: wire.cost_usd,
        context_tokens: wire.context_tokens,
        context_window: wire.context_window,
    }
}

impl From<Run> for pb::Run {
    fn from(run: Run) -> Self {
        pb::Run {
            id: run.id.0,
            thread_id: run.thread_id.0,
            status: run.status.number(),
            prompt: Some(run.prompt.into()),
            model: run.model,
            effort: number(run.effort),
            permission: number(run.permission),
            plan: run.plan,
            requested_at: run.requested_at.0,
            started_at: time(run.started_at),
            ended_at: time(run.ended_at),
            stop: run.stop.map(|stop| pb::Stop {
                requested_at: stop.requested_at.0,
                by: stop.by.number(),
                force: stop.force,
            }),
            failure: run.failure.map(|failure| pb::RunFailure {
                kind: failure.kind.number(),
                message: failure.message,
                retry_at: time(failure.retry_at),
                action_url: failure.action_url,
            }),
            usage: run.usage.as_ref().map(usage),
            files: (run.files.into_iter())
                .map(|file| pb::FileChange {
                    path: file.path,
                    added: file.added,
                    removed: file.removed,
                })
                .collect(),
            seq: run.seq,
        }
    }
}

impl TryFrom<pb::Run> for Run {
    type Error = Invalid;

    fn try_from(wire: pb::Run) -> Result<Self, Invalid> {
        let stop = |stop: pb::Stop| -> Result<Stop, Invalid> {
            Ok(Stop {
                requested_at: Time(stop.requested_at),
                by: said(stop.by, "by")?,
                force: stop.force,
            })
        };
        let failure = |failure: pb::RunFailure| -> Result<RunFailure, Invalid> {
            Ok(RunFailure {
                kind: said(failure.kind, "kind")?,
                message: failure.message,
                retry_at: of_time(failure.retry_at),
                action_url: failure.action_url,
            })
        };
        Ok(Run {
            id: RunId(wire.id),
            thread_id: ThreadId(wire.thread_id),
            status: said(wire.status, "status")?,
            prompt: required(wire.prompt, "prompt")?.into(),
            model: wire.model,
            effort: Enum::of(wire.effort)?,
            permission: Enum::of(wire.permission)?,
            plan: wire.plan,
            requested_at: Time(wire.requested_at),
            started_at: of_time(wire.started_at),
            ended_at: of_time(wire.ended_at),
            stop: wire.stop.map(stop).transpose()?,
            failure: wire.failure.map(failure).transpose()?,
            usage: wire.usage.map(of_usage),
            files: (wire.files.into_iter())
                .map(|file| FileChange {
                    path: file.path,
                    added: file.added,
                    removed: file.removed,
                })
                .collect(),
            seq: wire.seq,
        })
    }
}

impl From<Rows> for pb::Rows {
    fn from(rows: Rows) -> Self {
        pb::Rows {
            runs: rows.runs.into_iter().map(Into::into).collect(),
            items: rows.items.into_iter().map(Into::into).collect(),
            requests: rows.requests.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<pb::Rows> for Rows {
    type Error = Invalid;

    fn try_from(wire: pb::Rows) -> Result<Self, Invalid> {
        Ok(Rows {
            runs: wire
                .runs
                .into_iter()
                .map(Run::try_from)
                .collect::<Result<_, _>>()?,
            items: wire
                .items
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            requests: (wire.requests.into_iter())
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl From<ThreadSnapshot> for pb::ThreadSnapshot {
    fn from(snapshot: ThreadSnapshot) -> Self {
        let rows = Rows {
            runs: snapshot.runs,
            items: snapshot.items,
            requests: snapshot.requests,
        };
        pb::ThreadSnapshot {
            thread: Some(snapshot.thread.into()),
            beside: Some(snapshot.beside.into()),
            rows: Some(rows.into()),
        }
    }
}

impl TryFrom<pb::ThreadSnapshot> for ThreadSnapshot {
    type Error = Invalid;

    fn try_from(wire: pb::ThreadSnapshot) -> Result<Self, Invalid> {
        let rows = Rows::try_from(required(wire.rows, "rows")?)?;
        Ok(ThreadSnapshot {
            thread: required(wire.thread, "thread")?.try_into()?,
            beside: wire.beside.map(Into::into).unwrap_or_default(),
            runs: rows.runs,
            items: rows.items,
            requests: rows.requests,
        })
    }
}
