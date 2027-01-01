//! What a chat's info page shows of the chat, as the Mac's details card has it (`docs/chat.md`
//! 5.3): its subagents and how long each has worked, how full its conversation is, and how far
//! the plan of its task has come (5.5). What's said and what's counted is worked out here by the
//! rules the card goes by; what's timed goes as the times it's told from, for the app to count on
//! while it shows.

use koyo_chat_api::ids::Time;
use koyo_chat_api::model::{Item, ItemStatus, Subagent};
use koyo_chat_api::progress::{Plan, PlanPhase, PlanStep, StepStatus, Timed};
use koyo_chat_api::replica::Replica;
use koyo_chat_api::swarm::{Artifact, Orchestrator, Swarm};
use koyo_chat_api::words::{
    NEARLY_FULL, PlanNote, context_line, context_percent, percent, phase_count, plan_count,
    plan_doubted_at, subagent_status,
};
use serde::{Deserialize, Serialize};

/// What a chat's info page shows of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Info {
    /// Its subagents, in the order they started.
    pub subagents: Vec<Agent>,
    /// How full the conversation is, as of the last run that said.
    pub context: Option<Context>,
    /// The plan its agent keeps of its task.
    pub progress: Option<Progress>,
    /// The swarm coordinated from this chat, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swarm: Option<Swarm>,
    /// Structured Markdown artifacts written by this chat's agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<Artifact>,
    /// Live planner/executor state when the chat runs an Orchestrator model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<Orchestrator>,
}

/// A subagent: what it was asked to do, how it's doing and since when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub description: String,
    /// Its kind, the provider's.
    #[serde(rename = "agent_type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The chat of its own work, if it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// "Running", "Completed", "Failed".
    pub says: String,
    /// Whether it works now, rather than being done with.
    pub working: bool,
    pub failed: bool,
    pub timed: Option<Timed>,
}

/// How full a conversation is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub percent: u8,
    /// "42 % · 84k of 200k".
    pub says: String,
    /// Whether it's about to want compacting.
    pub nearly_full: bool,
}

/// How far a plan has come, and its phases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// How much of the task is done, from 0 to 1; none while no phase counts.
    pub share: Option<f32>,
    /// The share, "40%".
    pub percent: Option<String>,
    /// Its phases done, of those not skipped: "2 of 5".
    pub count: String,
    /// Whether every phase is over.
    pub closed: bool,
    pub timed: Option<Timed>,
    pub phases: Vec<Phase>,
    pub note: Option<Note>,
    /// When the plan is doubted, unless it changes before then: only while the chat works.
    pub doubted: Option<Doubted>,
}

/// A phase of the plan, its status over its sub-steps'.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phase {
    #[serde(flatten)]
    pub step: Step,
    /// Its sub-steps done, of those not skipped: "1/3"; none when it has none.
    pub count: Option<String>,
    pub steps: Vec<Step>,
}

/// A phase's own line, or a sub-step's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub title: String,
    pub detail: Option<String>,
    pub status: StepStatus,
    /// Whether it's under way: running, or waiting on the person.
    pub open: bool,
    pub timed: Option<Timed>,
}

/// What's said under the plan, and which note it is, which the app colours it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub kind: NoteKind,
    pub says: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    Now,
    Waiting,
    Paused,
}

/// When a plan with work open is taken to have been left behind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doubted {
    pub at: Time,
    /// When it last changed, which is said once it's doubted.
    pub updated: Time,
}

impl Info {
    /// What's shown of the chat `replica` holds, as it is now.
    pub fn of(replica: &Replica) -> Info {
        Info {
            subagents: replica.subagents().map(|(item, agent)| Agent::of(item, agent)).collect(),
            context: replica.context().map(|(held, room)| Context::of(held, room)),
            progress: (replica.thread.progress.as_ref()).map(|plan| Progress::of(plan, replica)),
            swarm: replica.thread.swarm.clone(),
            artifacts: replica.thread.artifacts.clone(),
            orchestrator: replica.thread.orchestrator.clone(),
        }
    }
}

impl Agent {
    fn of(item: &Item, agent: &Subagent) -> Agent {
        Agent {
            id: item.id.to_string(),
            description: agent.description.clone(),
            kind: agent.agent_type.clone(),
            thread_id: agent.thread_id.as_ref().map(ToString::to_string),
            says: subagent_status(item.status).to_owned(),
            working: item.status.is_open(),
            failed: item.status == ItemStatus::Failed,
            timed: agent.timed(),
        }
    }
}

impl Context {
    fn of(held: u64, room: u64) -> Context {
        let percent = context_percent(held, room);
        Context {
            percent,
            says: context_line(held, room),
            nearly_full: percent >= NEARLY_FULL,
        }
    }
}

impl Progress {
    fn of(plan: &Plan, replica: &Replica) -> Progress {
        let share = plan.share();
        Progress {
            share,
            percent: share.map(percent),
            count: plan_count(plan, None),
            closed: plan.is_closed(),
            timed: plan.timed(),
            phases: plan.phases.iter().map(Phase::of).collect(),
            note: PlanNote::of(plan, replica).map(Note::from),
            doubted: (plan_doubted_at(plan).filter(|_| replica.work().any())).map(|at| Doubted {
                at,
                updated: plan.updated_at.clone(),
            }),
        }
    }
}

impl Phase {
    fn of(phase: &PlanPhase) -> Phase {
        Phase {
            step: Step::of(&phase.step),
            count: phase_count(phase),
            steps: phase.steps.iter().map(Step::of).collect(),
        }
    }
}

impl Step {
    fn of(step: &PlanStep) -> Step {
        Step {
            id: step.id.clone(),
            title: step.title.clone(),
            detail: step.detail.clone(),
            status: step.status,
            open: step.status.is_open(),
            timed: step.timed(),
        }
    }
}

impl From<PlanNote> for Note {
    fn from(note: PlanNote) -> Note {
        Note {
            kind: match note {
                PlanNote::Now(_) => NoteKind::Now,
                PlanNote::Waiting => NoteKind::Waiting,
                PlanNote::Paused => NoteKind::Paused,
            },
            says: note.says(),
        }
    }
}

#[cfg(test)]
mod tests;
