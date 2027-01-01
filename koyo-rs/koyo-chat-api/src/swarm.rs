//! Swarm board snapshots and structured Markdown artifacts carried on a chat's [`Thread`].

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;
use serde::{Deserialize, Serialize};

use crate::convert::{Enum as _, said};
use crate::ids::ThreadId;

/// Where a swarm member stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmMemberState {
    Working,
    Waiting,
    Stopped,
    Killed,
}

/// A swarm's headline goal from `plan.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmGoal {
    pub title: String,
    pub line: String,
}

/// One outcome group of a swarm's plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmThread {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub members: Vec<String>,
}

/// One member of a swarm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmMember {
    pub name: String,
    pub role: String,
    pub state: SwarmMemberState,
    pub model: Option<String>,
    pub workspace: Option<String>,
    pub task: Option<String>,
    pub thread_id: Option<ThreadId>,
    pub last_seq: u64,
}

/// One post on a swarm's shared board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmPost {
    pub seq: u64,
    pub author: String,
    pub text: String,
    pub kind: Option<String>,
    pub channel: Option<String>,
    pub at: Option<String>,
}

/// A screenshot flagged by a swarm worker on the board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmScreenshot {
    pub path: String,
    pub caption: String,
    pub author: String,
    pub seq: u64,
}

/// A swarm coordinated from a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Swarm {
    pub id: String,
    pub title: String,
    pub goal: Option<SwarmGoal>,
    pub threads: Vec<SwarmThread>,
    pub members: Vec<SwarmMember>,
    pub posts: Vec<SwarmPost>,
    pub screenshots: Vec<SwarmScreenshot>,
}

/// A structured Markdown artifact written by a chat's agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub path: String,
    pub title: String,
    pub summary: Option<String>,
    pub user_facing: bool,
    pub request_feedback: bool,
    pub content: Option<String>,
}

/// Where an Orchestrator turn stands between its planner and executor models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrchestratorPhase {
    Planning,
    Executing,
}

/// Live state of a two-model Orchestrator conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Orchestrator {
    pub phase: OrchestratorPhase,
    pub planner_model: Option<String>,
    pub executor_model: Option<String>,
    pub active_model: Option<String>,
    pub handoffs: u64,
    pub plan_path: Option<String>,
}

impl From<Orchestrator> for pb::Orchestrator {
    fn from(orchestrator: Orchestrator) -> Self {
        pb::Orchestrator {
            phase: orchestrator.phase.number(),
            planner_model: orchestrator.planner_model,
            executor_model: orchestrator.executor_model,
            active_model: orchestrator.active_model,
            handoffs: orchestrator.handoffs,
            plan_path: orchestrator.plan_path,
        }
    }
}

impl TryFrom<pb::Orchestrator> for Orchestrator {
    type Error = Invalid;

    fn try_from(wire: pb::Orchestrator) -> Result<Self, Invalid> {
        Ok(Orchestrator {
            phase: said(wire.phase, "orchestrator phase")?,
            planner_model: wire.planner_model,
            executor_model: wire.executor_model,
            active_model: wire.active_model,
            handoffs: wire.handoffs,
            plan_path: wire.plan_path,
        })
    }
}

impl From<SwarmMemberState> for i32 {
    fn from(state: SwarmMemberState) -> Self {
        match state {
            SwarmMemberState::Working => pb::SwarmMemberState::Working as i32,
            SwarmMemberState::Waiting => pb::SwarmMemberState::Waiting as i32,
            SwarmMemberState::Stopped => pb::SwarmMemberState::Stopped as i32,
            SwarmMemberState::Killed => pb::SwarmMemberState::Killed as i32,
        }
    }
}

impl TryFrom<i32> for SwarmMemberState {
    type Error = Invalid;

    fn try_from(value: i32) -> Result<Self, Invalid> {
        match pb::SwarmMemberState::try_from(value) {
            Ok(pb::SwarmMemberState::Working) => Ok(Self::Working),
            Ok(pb::SwarmMemberState::Waiting) => Ok(Self::Waiting),
            Ok(pb::SwarmMemberState::Stopped) => Ok(Self::Stopped),
            Ok(pb::SwarmMemberState::Killed) => Ok(Self::Killed),
            _ => Err(Invalid(format!("unknown swarm member state {value}"))),
        }
    }
}

impl From<Swarm> for pb::Swarm {
    fn from(swarm: Swarm) -> Self {
        pb::Swarm {
            id: swarm.id,
            title: swarm.title,
            goal: swarm.goal.map(|goal| pb::SwarmGoal {
                title: goal.title,
                line: goal.line,
            }),
            threads: swarm
                .threads
                .into_iter()
                .map(|thread| pb::SwarmThread {
                    id: thread.id,
                    title: thread.title,
                    goal: thread.goal,
                    members: thread.members,
                })
                .collect(),
            members: swarm
                .members
                .into_iter()
                .map(|member| pb::SwarmMember {
                    name: member.name,
                    role: member.role,
                    state: member.state.into(),
                    model: member.model,
                    workspace: member.workspace,
                    task: member.task,
                    thread_id: member.thread_id.map(|id| id.0),
                    last_seq: member.last_seq,
                })
                .collect(),
            posts: swarm
                .posts
                .into_iter()
                .map(|post| pb::SwarmPost {
                    seq: post.seq,
                    author: post.author,
                    text: post.text,
                    kind: post.kind,
                    channel: post.channel,
                    at: post.at,
                })
                .collect(),
            screenshots: swarm
                .screenshots
                .into_iter()
                .map(|shot| pb::SwarmScreenshot {
                    path: shot.path,
                    caption: shot.caption,
                    author: shot.author,
                    seq: shot.seq,
                })
                .collect(),
        }
    }
}

impl TryFrom<pb::Swarm> for Swarm {
    type Error = Invalid;

    fn try_from(wire: pb::Swarm) -> Result<Self, Invalid> {
        let members = wire
            .members
            .into_iter()
            .map(|member| {
                Ok(SwarmMember {
                    name: member.name,
                    role: member.role,
                    state: SwarmMemberState::try_from(member.state)?,
                    model: member.model,
                    workspace: member.workspace,
                    task: member.task,
                    thread_id: member.thread_id.map(ThreadId),
                    last_seq: member.last_seq,
                })
            })
            .collect::<Result<Vec<_>, Invalid>>()?;
        Ok(Swarm {
            id: wire.id,
            title: wire.title,
            goal: wire.goal.map(|goal| SwarmGoal {
                title: goal.title,
                line: goal.line,
            }),
            threads: wire
                .threads
                .into_iter()
                .map(|thread| SwarmThread {
                    id: thread.id,
                    title: thread.title,
                    goal: thread.goal,
                    members: thread.members,
                })
                .collect(),
            members,
            posts: wire
                .posts
                .into_iter()
                .map(|post| SwarmPost {
                    seq: post.seq,
                    author: post.author,
                    text: post.text,
                    kind: post.kind,
                    channel: post.channel,
                    at: post.at,
                })
                .collect(),
            screenshots: wire
                .screenshots
                .into_iter()
                .map(|shot| SwarmScreenshot {
                    path: shot.path,
                    caption: shot.caption,
                    author: shot.author,
                    seq: shot.seq,
                })
                .collect(),
        })
    }
}

impl From<Artifact> for pb::Artifact {
    fn from(artifact: Artifact) -> Self {
        pb::Artifact {
            path: artifact.path,
            title: artifact.title,
            summary: artifact.summary,
            user_facing: artifact.user_facing,
            request_feedback: artifact.request_feedback,
            content: artifact.content,
        }
    }
}

impl From<pb::Artifact> for Artifact {
    fn from(wire: pb::Artifact) -> Self {
        Artifact {
            path: wire.path,
            title: wire.title,
            summary: wire.summary,
            user_facing: wire.user_facing,
            request_feedback: wire.request_feedback,
            content: wire.content,
        }
    }
}
