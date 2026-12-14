//! A move between hosts as the wire says it: how it stands and what stops it, what the window
//! asks of the host a worktree is current on, and what that host asks of the one it moves to.

use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::moves::Chat;
use koyo_proto::workspace::v1 as pb;

use super::model::{read_terminals, system, system_number, terminals};
use super::{Invalid, device, devices, key_bytes, keys_bytes, known, path, required, text};
use crate::model::WorktreeId;
use crate::moves::{
    Arriving, Asked, Checked, Coming, Copies, Destination, Going, MoveId, MoveState, Moving,
    Operation, Reason, Reception, Sent, Settled,
};

impl From<Moving> for pb::Moving {
    fn from(moving: Moving) -> Self {
        pb::Moving {
            to: key_bytes(&moving.to),
            state: Some(moving.state.into()),
        }
    }
}

impl TryFrom<pb::Moving> for Moving {
    type Error = Invalid;

    fn try_from(moving: pb::Moving) -> Result<Self, Invalid> {
        Ok(Moving {
            to: device(&moving.to)?,
            state: required(moving.state, "a move's state")?.try_into()?,
        })
    }
}

impl From<MoveState> for pb::MoveState {
    fn from(state: MoveState) -> Self {
        use pb::move_state::Kind;
        let kind = match state {
            MoveState::Waiting { chats } => Kind::Waiting(chats),
            MoveState::Moving { environment } => {
                Kind::UnderWay(pb::move_state::UnderWay { environment })
            }
            MoveState::Failed { reason } => Kind::Failed(reason.into()),
        };
        pb::MoveState { kind: Some(kind) }
    }
}

impl TryFrom<pb::MoveState> for MoveState {
    type Error = Invalid;

    fn try_from(state: pb::MoveState) -> Result<Self, Invalid> {
        use pb::move_state::Kind;
        Ok(match required(state.kind, "a move's state")? {
            Kind::Waiting(chats) => MoveState::Waiting { chats },
            Kind::UnderWay(under_way) => MoveState::Moving {
                environment: under_way.environment,
            },
            Kind::Failed(reason) => MoveState::Failed {
                reason: reason.try_into()?,
            },
        })
    }
}

impl From<Reason> for pb::Reason {
    fn from(reason: Reason) -> Self {
        use pb::reason::{Kind, Plain};
        let plain = |plain: Plain| Kind::Plain(plain.into());
        let kind = match reason {
            Reason::MainCheckout => plain(Plain::MainCheckout),
            Reason::Detached => plain(Plain::Detached),
            Reason::Offline => plain(Plain::Offline),
            Reason::Behind { host, needs } => Kind::Behind(pb::reason::Behind {
                host: key_bytes(&host),
                needs,
            }),
            Reason::NoGit => plain(Plain::NoGit),
            Reason::NotReady { readiness } => Kind::NotReady(readiness.into()),
            Reason::NoEnvironment => plain(Plain::NoEnvironment),
            Reason::UnderWay { operation } => {
                Kind::UnderWay(pb::Operation::from(operation).into())
            }
            Reason::Submodules => plain(Plain::Submodules),
            Reason::LfsFiles => plain(Plain::LfsFiles),
            Reason::BranchAhead => plain(Plain::BranchAhead),
            Reason::BranchOpen => plain(Plain::BranchOpen),
            Reason::ParkedChanged => plain(Plain::ParkedChanged),
            Reason::Moving => plain(Plain::Moving),
            Reason::Failed { detail } => Kind::Failed(detail),
        };
        pb::Reason { kind: Some(kind) }
    }
}

impl TryFrom<pb::Reason> for Reason {
    type Error = Invalid;

    fn try_from(reason: pb::Reason) -> Result<Self, Invalid> {
        use pb::reason::Kind;
        Ok(match required(reason.kind, "a reason's kind")? {
            Kind::Plain(plain) => plain_reason(plain)?,
            Kind::Behind(behind) => Reason::Behind {
                host: device(&behind.host)?,
                needs: behind.needs,
            },
            Kind::NotReady(readiness) => Reason::NotReady {
                readiness: readiness.try_into()?,
            },
            Kind::UnderWay(operation) => Reason::UnderWay {
                operation: read_operation(operation)?,
            },
            Kind::Failed(detail) => Reason::Failed { detail },
        })
    }
}

/// A reason that says nothing more than itself, as the wire numbers it.
fn plain_reason(number: i32) -> Result<Reason, Invalid> {
    use pb::reason::Plain;
    known(number, "a reason", |number| {
        Some(match Plain::try_from(number).ok()? {
            Plain::MainCheckout => Reason::MainCheckout,
            Plain::Detached => Reason::Detached,
            Plain::Offline => Reason::Offline,
            Plain::NoGit => Reason::NoGit,
            Plain::NoEnvironment => Reason::NoEnvironment,
            Plain::Submodules => Reason::Submodules,
            Plain::LfsFiles => Reason::LfsFiles,
            Plain::BranchAhead => Reason::BranchAhead,
            Plain::BranchOpen => Reason::BranchOpen,
            Plain::ParkedChanged => Reason::ParkedChanged,
            Plain::Moving => Reason::Moving,
            Plain::Unspecified => return None,
        })
    })
}

impl From<Operation> for pb::Operation {
    fn from(operation: Operation) -> Self {
        match operation {
            Operation::Merge => pb::Operation::Merge,
            Operation::Rebase => pb::Operation::Rebase,
            Operation::CherryPick => pb::Operation::CherryPick,
            Operation::Revert => pb::Operation::Revert,
        }
    }
}

/// An operation git stops part way through, as the wire numbers it.
fn read_operation(number: i32) -> Result<Operation, Invalid> {
    known(number, "an operation", |number| {
        Some(match pb::Operation::try_from(number).ok()? {
            pb::Operation::Merge => Operation::Merge,
            pb::Operation::Rebase => Operation::Rebase,
            pb::Operation::CherryPick => Operation::CherryPick,
            pb::Operation::Revert => Operation::Revert,
            pb::Operation::Unspecified => return None,
        })
    })
}

impl From<Arriving> for pb::Arriving {
    fn from(arriving: Arriving) -> Self {
        let kind = match arriving {
            Arriving::First { files } => pb::arriving::Kind::First(pb::arriving::First {
                files: files.into_iter().map(Into::into).collect(),
            }),
            Arriving::Parked => pb::arriving::Kind::Parked(pb::arriving::Parked {}),
        };
        pb::Arriving { kind: Some(kind) }
    }
}

impl TryFrom<pb::Arriving> for Arriving {
    type Error = Invalid;

    fn try_from(arriving: pb::Arriving) -> Result<Self, Invalid> {
        Ok(match required(arriving.kind, "an arrival's kind")? {
            pb::arriving::Kind::First(first) => Arriving::First {
                files: first.files.into_iter().map(Into::into).collect(),
            },
            pb::arriving::Kind::Parked(_) => Arriving::Parked,
        })
    }
}

impl From<Destination> for pb::Destination {
    fn from(destination: Destination) -> Self {
        let going = match destination.going {
            Going::Arrives { arrival } => pb::destination::Going::Arrives(arrival.into()),
            Going::Stopped { reason } => pb::destination::Going::Stopped(reason.into()),
        };
        pb::Destination {
            host: key_bytes(&destination.host),
            going: Some(going),
        }
    }
}

impl TryFrom<pb::Destination> for Destination {
    type Error = Invalid;

    fn try_from(destination: pb::Destination) -> Result<Self, Invalid> {
        let going = match required(destination.going, "how a move would go")? {
            pb::destination::Going::Arrives(arrival) => Going::Arrives {
                arrival: arrival.try_into()?,
            },
            pb::destination::Going::Stopped(reason) => Going::Stopped {
                reason: reason.try_into()?,
            },
        };
        Ok(Destination {
            host: device(&destination.host)?,
            going,
        })
    }
}

impl From<Asked> for pb::AskMoveResponse {
    fn from(asked: Asked) -> Self {
        let asked = match asked {
            Asked::Movable {
                chats,
                terminals: stopping,
                destinations,
            } => pb::ask_move_response::Asked::Movable(pb::ask_move_response::Movable {
                chats: (chats.into_iter())
                    .map(|chat| pb::Chat {
                        thread_id: chat.thread_id.0,
                        at_work: chat.at_work,
                    })
                    .collect(),
                terminals: terminals(stopping),
                destinations: destinations.into_iter().map(Into::into).collect(),
            }),
            Asked::Unmovable { reason } => {
                pb::ask_move_response::Asked::Unmovable(reason.into())
            }
        };
        pb::AskMoveResponse { asked: Some(asked) }
    }
}

impl TryFrom<pb::AskMoveResponse> for Asked {
    type Error = Invalid;

    fn try_from(asked: pb::AskMoveResponse) -> Result<Self, Invalid> {
        Ok(match required(asked.asked, "what a move would take")? {
            pb::ask_move_response::Asked::Movable(movable) => Asked::Movable {
                chats: (movable.chats.into_iter())
                    .map(|chat| Chat {
                        thread_id: ThreadId(chat.thread_id),
                        at_work: chat.at_work,
                    })
                    .collect(),
                terminals: read_terminals(movable.terminals)?,
                destinations: (movable.destinations.into_iter())
                    .map(TryInto::try_into)
                    .collect::<Result<_, _>>()?,
            },
            pb::ask_move_response::Asked::Unmovable(reason) => Asked::Unmovable {
                reason: reason.try_into()?,
            },
        })
    }
}

impl From<MoveId> for pb::StartMoveResponse {
    fn from(started: MoveId) -> Self {
        pb::StartMoveResponse { move_id: started.0 }
    }
}

impl From<pb::StartMoveResponse> for MoveId {
    fn from(started: pb::StartMoveResponse) -> Self {
        MoveId(started.move_id)
    }
}

impl From<Checked> for pb::CheckMoveResponse {
    fn from(checked: Checked) -> Self {
        use pb::check_move_response::{Arrival, Checked as Kind};
        let checked = match checked {
            Checked::First { tip } => Kind::First(Arrival { tip }),
            Checked::Parked { tip } => Kind::Parked(Arrival { tip }),
            Checked::Refused { reason } => Kind::Refused(reason.into()),
        };
        pb::CheckMoveResponse {
            checked: Some(checked),
        }
    }
}

impl TryFrom<pb::CheckMoveResponse> for Checked {
    type Error = Invalid;

    fn try_from(checked: pb::CheckMoveResponse) -> Result<Self, Invalid> {
        use pb::check_move_response::Checked as Kind;
        Ok(match required(checked.checked, "how a move would arrive")? {
            Kind::First(arrival) => Checked::First { tip: arrival.tip },
            Kind::Parked(arrival) => Checked::Parked { tip: arrival.tip },
            Kind::Refused(reason) => Checked::Refused {
                reason: reason.try_into()?,
            },
        })
    }
}

impl From<Sent> for pb::Sent {
    fn from(sent: Sent) -> Self {
        pb::Sent {
            tip: sent.tip,
            staged: sent.staged,
            work: sent.work,
        }
    }
}

impl From<pb::Sent> for Sent {
    fn from(sent: pb::Sent) -> Self {
        Sent {
            tip: sent.tip,
            staged: sent.staged,
            work: sent.work,
        }
    }
}

impl From<Coming> for pb::ReceiveMoveRequest {
    fn from(coming: Coming) -> Self {
        pb::ReceiveMoveRequest {
            move_id: coming.id.0,
            key: Some(coming.key.into()),
            name: coming.name,
            origin: coming.origin,
            worktree: coming.worktree.0,
            called: coming.called,
            branch: coming.branch,
            sent: Some(coming.sent.into()),
            carried: coming.carried,
            moves: coming.moves,
            parked: keys_bytes(&coming.parked),
            environment: coming.environment,
            identity: coming.identity.map(Into::into),
        }
    }
}

impl TryFrom<pb::ReceiveMoveRequest> for Coming {
    type Error = Invalid;

    fn try_from(coming: pb::ReceiveMoveRequest) -> Result<Self, Invalid> {
        Ok(Coming {
            id: MoveId(coming.move_id),
            key: required(coming.key, "the project's key")?.try_into()?,
            name: coming.name,
            origin: coming.origin,
            worktree: WorktreeId(coming.worktree),
            called: coming.called,
            branch: coming.branch,
            sent: required(coming.sent, "the work sent")?.into(),
            carried: coming.carried,
            moves: coming.moves,
            parked: devices(&coming.parked)?,
            environment: coming.environment,
            identity: coming.identity.map(Into::into),
        })
    }
}

impl From<Reception> for pb::Reception {
    fn from(reception: Reception) -> Self {
        use pb::reception::{Arrived, Kind, Receiving};
        let kind = match reception {
            Reception::Receiving { environment } => Kind::Receiving(Receiving { environment }),
            Reception::Arrived { folder, system } => Kind::Arrived(Arrived {
                folder: text(&folder),
                system: system_number(system),
            }),
            Reception::Refused { reason } => Kind::Refused(reason.into()),
            Reception::Failed { detail } => Kind::Failed(detail),
        };
        pb::Reception { kind: Some(kind) }
    }
}

impl TryFrom<pb::Reception> for Reception {
    type Error = Invalid;

    fn try_from(reception: pb::Reception) -> Result<Self, Invalid> {
        use pb::reception::Kind;
        Ok(match required(reception.kind, "how a move is received")? {
            Kind::Receiving(receiving) => Reception::Receiving {
                environment: receiving.environment,
            },
            Kind::Arrived(arrived) => Reception::Arrived {
                folder: path(arrived.folder),
                system: system(arrived.system)?,
            },
            Kind::Refused(reason) => Reception::Refused {
                reason: reason.try_into()?,
            },
            Kind::Failed(detail) => Reception::Failed { detail },
        })
    }
}

impl From<Reception> for pb::ReceiveMoveResponse {
    fn from(reception: Reception) -> Self {
        pb::ReceiveMoveResponse {
            reception: Some(reception.into()),
        }
    }
}

impl TryFrom<pb::ReceiveMoveResponse> for Reception {
    type Error = Invalid;

    fn try_from(received: pb::ReceiveMoveResponse) -> Result<Self, Invalid> {
        required(received.reception, "how the move is received")?.try_into()
    }
}

impl From<Reception> for pb::FollowReceptionResponse {
    fn from(reception: Reception) -> Self {
        pb::FollowReceptionResponse {
            reception: Some(reception.into()),
        }
    }
}

impl TryFrom<pb::FollowReceptionResponse> for Reception {
    type Error = Invalid;

    fn try_from(followed: pb::FollowReceptionResponse) -> Result<Self, Invalid> {
        required(followed.reception, "how the move is received")?.try_into()
    }
}

impl From<Settled> for pb::SettleMoveResponse {
    fn from(settled: Settled) -> Self {
        pb::SettleMoveResponse {
            whole: settled.whole,
        }
    }
}

impl From<pb::SettleMoveResponse> for Settled {
    fn from(settled: pb::SettleMoveResponse) -> Self {
        Settled {
            whole: settled.whole,
        }
    }
}

impl From<Copies> for pb::ListWorktreeCopiesResponse {
    fn from(copies: Copies) -> Self {
        pb::ListWorktreeCopiesResponse {
            parked: keys_bytes(&copies.parked),
            owed: keys_bytes(&copies.owed),
        }
    }
}

impl TryFrom<pb::ListWorktreeCopiesResponse> for Copies {
    type Error = Invalid;

    fn try_from(copies: pb::ListWorktreeCopiesResponse) -> Result<Self, Invalid> {
        Ok(Copies {
            parked: devices(&copies.parked)?,
            owed: devices(&copies.owed)?,
        })
    }
}
