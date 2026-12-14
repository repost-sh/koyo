//! Cloud on a host, how a worktree's container stands, and how a step under way goes, as the wire
//! says them.

use koyo_proto::workspace::v1 as pb;

use super::{Invalid, known, required};
use crate::cloud::{Check, Cloud, Pool, Readiness, Step, Unready};
use crate::container::{ContainerFailure, ContainerState, ContainerStep, ProjectPart};
use crate::pace::{Count, Pace};

impl From<Cloud> for pb::Cloud {
    fn from(cloud: Cloud) -> Self {
        pb::Cloud {
            incus: cloud.incus,
            pool: cloud.pool.map(|pool| pb::Pool {
                size: pool.size,
                free: pool.free,
            }),
            readiness: Some(cloud.readiness.into()),
        }
    }
}

impl TryFrom<pb::Cloud> for Cloud {
    type Error = Invalid;

    fn try_from(cloud: pb::Cloud) -> Result<Self, Invalid> {
        Ok(Cloud {
            incus: cloud.incus,
            pool: cloud.pool.map(|pool| Pool {
                size: pool.size,
                free: pool.free,
            }),
            readiness: required(cloud.readiness, "Cloud's readiness")?.try_into()?,
        })
    }
}

impl From<Cloud> for pb::FollowCloudResponse {
    fn from(cloud: Cloud) -> Self {
        pb::FollowCloudResponse {
            cloud: Some(cloud.into()),
        }
    }
}

impl TryFrom<pb::FollowCloudResponse> for Cloud {
    type Error = Invalid;

    fn try_from(followed: pb::FollowCloudResponse) -> Result<Self, Invalid> {
        required(followed.cloud, "Cloud on the host")?.try_into()
    }
}

impl From<Readiness> for pb::Readiness {
    fn from(readiness: Readiness) -> Self {
        use pb::readiness::{Kind, NotReady, Preparing, Ready};
        let kind = match readiness {
            Readiness::Ready => Kind::Ready(Ready {}),
            Readiness::Preparing { done, step } => Kind::Preparing(Preparing {
                done: steps(done),
                step: step.map(Into::into),
            }),
            Readiness::NotReady {
                reason,
                done,
                failed,
            } => Kind::NotReady(NotReady {
                reason: Some(reason.into()),
                done: steps(done),
                failed: failed.map(Into::into),
            }),
        };
        pb::Readiness { kind: Some(kind) }
    }
}

impl TryFrom<pb::Readiness> for Readiness {
    type Error = Invalid;

    fn try_from(readiness: pb::Readiness) -> Result<Self, Invalid> {
        use pb::readiness::Kind;
        Ok(match required(readiness.kind, "a readiness's kind")? {
            Kind::Ready(_) => Readiness::Ready,
            Kind::Preparing(preparing) => Readiness::Preparing {
                done: read_steps(preparing.done)?,
                step: preparing.step.map(TryInto::try_into).transpose()?,
            },
            Kind::NotReady(not_ready) => Readiness::NotReady {
                reason: required(not_ready.reason, "why it isn't ready")?.try_into()?,
                done: read_steps(not_ready.done)?,
                failed: not_ready.failed.map(TryInto::try_into).transpose()?,
            },
        })
    }
}

fn steps(steps: Vec<Step>) -> Vec<pb::Step> {
    steps.into_iter().map(Into::into).collect()
}

fn read_steps(steps: Vec<pb::Step>) -> Result<Vec<Step>, Invalid> {
    steps.into_iter().map(TryInto::try_into).collect()
}

impl From<Step> for pb::Step {
    fn from(step: Step) -> Self {
        use pb::step::{Kind, Plain, Storage};
        let kind = match step {
            Step::Storage { size, left } => Kind::Storage(Storage { size, left }),
            Step::Network => Kind::Plain(Plain::Network.into()),
            Step::Base => Kind::Plain(Plain::Base.into()),
        };
        pb::Step { kind: Some(kind) }
    }
}

impl TryFrom<pb::Step> for Step {
    type Error = Invalid;

    fn try_from(step: pb::Step) -> Result<Self, Invalid> {
        use pb::step::{Kind, Plain};
        Ok(match required(step.kind, "a step's kind")? {
            Kind::Storage(storage) => Step::Storage {
                size: storage.size,
                left: storage.left,
            },
            Kind::Plain(plain) => known(plain, "a step", |plain| {
                match Plain::try_from(plain).ok()? {
                    Plain::Network => Some(Step::Network),
                    Plain::Base => Some(Step::Base),
                    Plain::Unspecified => None,
                }
            })?,
        })
    }
}

impl From<Unready> for pb::Unready {
    fn from(unready: Unready) -> Self {
        use pb::unready::{Kind, NoMemory, NoNetwork, NoSpace, Plain};
        let kind = match unready {
            Unready::NotLinux => Kind::Plain(Plain::NotLinux.into()),
            Unready::NoIncus => Kind::Plain(Plain::NoIncus.into()),
            Unready::NotAllowed => Kind::Plain(Plain::NotAllowed.into()),
            Unready::NoSpace { free, keeps } => Kind::NoSpace(NoSpace { free, keeps }),
            Unready::NoMemory { total, keeps } => Kind::NoMemory(NoMemory { total, keeps }),
            Unready::NoNetwork { bridge, failed } => Kind::NoNetwork(NoNetwork {
                bridge,
                failed: pb::Check::from(failed).into(),
            }),
            Unready::Failed { detail } => Kind::Failed(detail),
        };
        pb::Unready { kind: Some(kind) }
    }
}

impl TryFrom<pb::Unready> for Unready {
    type Error = Invalid;

    fn try_from(unready: pb::Unready) -> Result<Self, Invalid> {
        use pb::unready::{Kind, Plain};
        Ok(match required(unready.kind, "why it isn't ready")? {
            Kind::Plain(plain) => known(plain, "a reason it isn't ready", |plain| {
                match Plain::try_from(plain).ok()? {
                    Plain::NotLinux => Some(Unready::NotLinux),
                    Plain::NoIncus => Some(Unready::NoIncus),
                    Plain::NotAllowed => Some(Unready::NotAllowed),
                    Plain::Unspecified => None,
                }
            })?,
            Kind::NoSpace(space) => Unready::NoSpace {
                free: space.free,
                keeps: space.keeps,
            },
            Kind::NoMemory(memory) => Unready::NoMemory {
                total: memory.total,
                keeps: memory.keeps,
            },
            Kind::NoNetwork(network) => Unready::NoNetwork {
                bridge: network.bridge,
                failed: known(network.failed, "a network check", |number| {
                    match pb::Check::try_from(number).ok()? {
                        pb::Check::Address => Some(Check::Address),
                        pb::Check::Name => Some(Check::Name),
                        pb::Check::Https => Some(Check::Https),
                        pb::Check::Unspecified => None,
                    }
                })?,
            },
            Kind::Failed(detail) => Unready::Failed { detail },
        })
    }
}

impl From<Check> for pb::Check {
    fn from(check: Check) -> Self {
        match check {
            Check::Address => pb::Check::Address,
            Check::Name => pb::Check::Name,
            Check::Https => pb::Check::Https,
        }
    }
}

impl From<ContainerState> for pb::ContainerState {
    fn from(state: ContainerState) -> Self {
        use pb::container_state::{Failed, Kind, Running, Working};
        let kind = match state {
            ContainerState::Working { step, pace } => Kind::Working(Working {
                step: pb::ContainerStep::from(step).into(),
                pace: Some(pace.into()),
            }),
            ContainerState::Running => Kind::Running(Running {}),
            ContainerState::Failed { step, failure } => Kind::Failed(Failed {
                step: pb::ContainerStep::from(step).into(),
                failure: Some(failure.into()),
            }),
        };
        pb::ContainerState { kind: Some(kind) }
    }
}

impl TryFrom<pb::ContainerState> for ContainerState {
    type Error = Invalid;

    fn try_from(state: pb::ContainerState) -> Result<Self, Invalid> {
        use pb::container_state::Kind;
        Ok(match required(state.kind, "a container's state")? {
            Kind::Working(working) => ContainerState::Working {
                step: container_step(working.step)?,
                pace: required(working.pace, "a step's pace")?.into(),
            },
            Kind::Running(_) => ContainerState::Running,
            Kind::Failed(failed) => ContainerState::Failed {
                step: container_step(failed.step)?,
                failure: required(failed.failure, "what failed")?.try_into()?,
            },
        })
    }
}

impl From<ContainerFailure> for pb::ContainerFailure {
    fn from(failure: ContainerFailure) -> Self {
        use pb::container_failure::{By, Project};
        let by = match failure {
            ContainerFailure::Koyo { why } => By::Koyo(why),
            ContainerFailure::Project { part, detail } => By::Project(Project {
                part: pb::ProjectPart::from(part).into(),
                detail,
            }),
        };
        pb::ContainerFailure { by: Some(by) }
    }
}

impl TryFrom<pb::ContainerFailure> for ContainerFailure {
    type Error = Invalid;

    fn try_from(failure: pb::ContainerFailure) -> Result<Self, Invalid> {
        use pb::container_failure::By;
        Ok(match required(failure.by, "whose work failed")? {
            By::Koyo(why) => ContainerFailure::Koyo { why },
            By::Project(project) => ContainerFailure::Project {
                part: project_part(project.part)?,
                detail: project.detail,
            },
        })
    }
}

impl From<ProjectPart> for pb::ProjectPart {
    fn from(part: ProjectPart) -> Self {
        match part {
            ProjectPart::Nix => pb::ProjectPart::Nix,
            ProjectPart::Install => pb::ProjectPart::Install,
            ProjectPart::Services => pb::ProjectPart::Services,
            ProjectPart::Start => pb::ProjectPart::Start,
        }
    }
}

/// A part of the project's own, as the wire numbers it.
pub(super) fn project_part(number: i32) -> Result<ProjectPart, Invalid> {
    known(number, "a part of the project's", |number| {
        Some(match pb::ProjectPart::try_from(number).ok()? {
            pb::ProjectPart::Nix => ProjectPart::Nix,
            pb::ProjectPart::Install => ProjectPart::Install,
            pb::ProjectPart::Services => ProjectPart::Services,
            pb::ProjectPart::Start => ProjectPart::Start,
            pb::ProjectPart::Unspecified => return None,
        })
    })
}

impl From<ContainerStep> for pb::ContainerStep {
    fn from(step: ContainerStep) -> Self {
        match step {
            ContainerStep::Environment => pb::ContainerStep::Environment,
            ContainerStep::Container => pb::ContainerStep::Container,
            ContainerStep::Install => pb::ContainerStep::Install,
            ContainerStep::Services => pb::ContainerStep::Services,
            ContainerStep::Start => pb::ContainerStep::Start,
        }
    }
}

/// A step of a container's making, as the wire numbers it.
fn container_step(number: i32) -> Result<ContainerStep, Invalid> {
    known(number, "a container's step", |number| {
        Some(match pb::ContainerStep::try_from(number).ok()? {
            pb::ContainerStep::Environment => ContainerStep::Environment,
            pb::ContainerStep::Container => ContainerStep::Container,
            pb::ContainerStep::Install => ContainerStep::Install,
            pb::ContainerStep::Services => ContainerStep::Services,
            pb::ContainerStep::Start => ContainerStep::Start,
            pb::ContainerStep::Unspecified => return None,
        })
    })
}

impl From<Pace> for pb::Pace {
    fn from(pace: Pace) -> Self {
        pb::Pace {
            since: pace.since,
            count: pace.count.map(|count| pb::Count {
                done: count.done,
                of: count.of,
            }),
            takes: pace.takes,
            after: pace.after,
        }
    }
}

impl From<pb::Pace> for Pace {
    fn from(pace: pb::Pace) -> Self {
        Pace {
            since: pace.since,
            count: pace.count.map(|count| Count {
                done: count.done,
                of: count.of,
            }),
            takes: pace.takes,
            after: pace.after,
        }
    }
}
