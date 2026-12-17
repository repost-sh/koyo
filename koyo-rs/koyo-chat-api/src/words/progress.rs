//! What a chat's details card says of the plan its agent keeps (`docs/chat.md` 5.5): how far it
//! has come, how long its steps took and whether it's gone quiet, as Claude Code's progress pane
//! said it.

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};

use super::{elapsed, parsed};
use crate::ids::Time;
use crate::progress::{Plan, PlanPhase, PlanStep, Timed};
use crate::replica::Replica;

/// How long a plan with work open goes unchanged before it's doubted.
const STALE_AFTER: i64 = 10 * 60;

/// A length of time as the card says it: "30s", "8m", "1h 05m".
pub fn span(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes < 1 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m")
    } else {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    }
}

/// A share as a percentage: "88%".
pub fn percent(share: f32) -> String {
    format!("{}%", (share.clamp(0., 1.) * 100.).round() as u8)
}

/// How far the plan has come: "2 of 5 · 40%", its phases done of those not skipped, and its
/// share, `Plan::share`.
pub fn plan_count(plan: &Plan, share: Option<f32>) -> String {
    let (done, counted) = plan.phases_done();
    match share {
        Some(share) => format!("{done} of {counted} · {}", percent(share)),
        None => format!("{done} of {counted}"),
    }
}

/// How far a phase has come: "1/3", its sub-steps done of those not skipped; none when it has none.
pub fn phase_count(phase: &PlanPhase) -> Option<String> {
    let (done, counted) = phase.steps_done();
    (!phase.steps.is_empty()).then(|| format!("{done}/{counted}"))
}

/// What's said under a chat's plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanNote {
    /// The agent's line on what it's doing, while the chat works.
    Now(String),
    /// The chat waits on the person.
    Waiting,
    /// Nothing runs until the next message.
    Paused,
}

impl PlanNote {
    /// What's said under `plan`, the chat's that `replica` holds: what its agent says it's doing
    /// while the chat works, or, while it doesn't and work is open, why nothing runs.
    pub fn of(plan: &Plan, replica: &Replica) -> Option<PlanNote> {
        if replica.work().any() {
            plan.now.clone().map(PlanNote::Now)
        } else if plan.is_closed() {
            None
        } else if replica.asking().is_some() {
            Some(PlanNote::Waiting)
        } else {
            Some(PlanNote::Paused)
        }
    }

    pub fn says(&self) -> String {
        match self {
            PlanNote::Now(doing) => format!("Now: {doing}"),
            PlanNote::Waiting => "Waiting on you".to_owned(),
            PlanNote::Paused => "Paused until the next message".to_owned(),
        }
    }
}

/// How long a step has run, or ran, to `now` while it goes on: nothing before it starts, nor for
/// one over in under a second.
pub fn step_time(step: &PlanStep, now: DateTime<Utc>) -> Option<String> {
    let Timed { from, until } = step.timed()?;
    let seconds = elapsed(&from, until.as_ref(), now)?;
    (seconds >= 1).then(|| span(seconds.unsigned_abs()))
}

/// How long the task has gone on: from its first start to `now`, or to the last close once every
/// step is over.
pub fn plan_time(plan: &Plan, now: DateTime<Utc>) -> Option<String> {
    let Timed { from, until } = plan.timed()?;
    let seconds = elapsed(&from, until.as_ref(), now)?.max(0);
    Some(span(seconds.unsigned_abs()))
}

/// When a plan with work open is doubted, unless it changes before then.
pub fn plan_doubted_at(plan: &Plan) -> Option<Time> {
    let at = doubted(plan)?.to_rfc3339_opts(SecondsFormat::Millis, true);
    Some(Time(at))
}

fn doubted(plan: &Plan) -> Option<DateTime<Utc>> {
    let updated = parsed(&plan.updated_at).filter(|_| !plan.is_closed())?;
    Some((updated + TimeDelta::seconds(STALE_AFTER)).to_utc())
}

/// "Plan last updated 12m ago", once it has gone unchanged long enough to doubt while work is open.
pub fn plan_stale(plan: &Plan, now: DateTime<Utc>) -> Option<String> {
    doubted(plan).filter(|at| *at <= now)?;
    let age = elapsed(&plan.updated_at, None, now)?;
    Some(format!("Plan last updated {} ago", span(age.unsigned_abs())))
}
