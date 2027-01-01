//! The host's values on the wire, `proto/koyo/chat/v1`, both ways: what a client sends, what the
//! host answers, and what a stand-in for the host answers in a test. Out of the wire a message
//! that lacks what its value needs is [`Invalid`]. The `.proto` files are the reference for
//! each message; nothing here decides what a call means.

pub mod calls;
pub mod events;
pub mod failure;
mod items;
mod lists;
mod model;
mod moves;
mod pictures;
mod requests;
pub mod served;

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;

use crate::cli::{CliChatState, Setup};
use crate::limits::{LimitStatus, LimitWindowName};
use crate::methods::{ClientKind, DeliveredAs, Delivery};
use crate::model::{
    Brief, CompactionTrigger, Delivered, Effort, FailureKind, ItemStatus, Mode, NoticeLevel,
    RunStatus, Status, StoppedBy, TitleSource, TodoStatus, ToolFamily,
};
use crate::progress::StepStatus;
use crate::providers::ProviderState;
use crate::requests::{Decision, PlanDecision, RequestKind, RequestStatus};
use crate::swarm::OrchestratorPhase;

/// A value of the host's own that the wire says as a number of one of its enums, zero saying none.
pub(crate) trait Enum: Sized {
    /// The number that says it.
    fn number(self) -> i32;

    /// What `number` says: none for zero; a number this side doesn't know is [`Invalid`].
    fn of(number: i32) -> Result<Option<Self>, Invalid>;
}

/// `value` on the wire; none as zero.
pub(crate) fn number<E: Enum>(value: Option<E>) -> i32 {
    value.map_or(0, Enum::number)
}

/// What `number`, which the message must say, says of `name`.
pub(crate) fn said<E: Enum>(number: i32, name: &str) -> Result<E, Invalid> {
    E::of(number)?.ok_or_else(|| Invalid(format!("{name} is missing")))
}

macro_rules! enums {
    ($($domain:ident => $wire:ident { $($value:ident),* $(,)? })*) => {$(
        impl Enum for $domain {
            fn number(self) -> i32 {
                match self {
                    $($domain::$value => pb::$wire::$value as i32,)*
                }
            }

            fn of(number: i32) -> Result<Option<Self>, Invalid> {
                match pb::$wire::try_from(number) {
                    $(Ok(pb::$wire::$value) => Ok(Some($domain::$value)),)*
                    Ok(pb::$wire::Unspecified) => Ok(None),
                    Err(_) => Err(Invalid(format!(
                        "{} {number} isn't one this client knows",
                        stringify!($wire)
                    ))),
                }
            }
        }
    )*};
}

enums! {
    Mode => Mode { Ask, AcceptEdits, Auto, FullAccess }
    Effort => Effort { Low, Medium, High, Xhigh, Max }
    Brief => Brief { Environment }
    TitleSource => TitleSource { Seed, Generated, User }
    StepStatus => StepStatus { Pending, Running, Done, Blocked, Skipped }
    RunStatus => RunStatus {
        Queued, Starting, Running, Stopping, Completed, Interrupted, Failed, Removed,
    }
    FailureKind => FailureKind { Api, UsageLimit, Auth, Suspended, Overloaded, Process, Host }
    StoppedBy => StoppedBy { Person, Host }
    ItemStatus => ItemStatus { Pending, Running, Completed, Failed, Declined, Interrupted }
    Delivered => Delivered { Turn, Steer }
    ToolFamily => ToolFamily {
        Command, Read, Edit, Search, Web, Mcp, Agent, Todo, Skill, Other,
    }
    TodoStatus => TodoStatus { Pending, InProgress, Completed }
    CompactionTrigger => CompactionTrigger { Manual, Auto }
    NoticeLevel => NoticeLevel { Info, Warning, Error }
    RequestKind => RequestKind { Approval, Question, Plan }
    RequestStatus => RequestStatus { Pending, Answered, Cancelled, Expired }
    Decision => Decision { Allow, AllowSession, Deny, Cancel }
    PlanDecision => PlanDecision { Implement, Dismiss }
    Status => ThreadStatus { Idle, Working, Failed }
    LimitStatus => LimitStatus { Allowed, AllowedWarning, Rejected }
    LimitWindowName => LimitWindowName {
        FiveHour, SevenDay, SevenDayOpus, SevenDaySonnet, SevenDayOverageIncluded, Overage,
    }
    ProviderState => ProviderState { Ready, Missing, SignedOut, Error }
    Setup => CliSetup { Needed, Done }
    CliChatState => CliChatState { Idle, Working, NeedsYou, Ended }
    Delivery => Delivery { Auto, Queue }
    DeliveredAs => DeliveredAs { Started, Queued, Steered }
    OrchestratorPhase => OrchestratorPhase { Planning, Executing }
}

impl From<ClientKind> for pb::ClientKind {
    fn from(kind: ClientKind) -> Self {
        match kind {
            ClientKind::App => pb::ClientKind::App,
            ClientKind::Mobile => pb::ClientKind::Mobile,
            ClientKind::Koyo => pb::ClientKind::Koyo,
            ClientKind::Cli => pb::ClientKind::Cli,
            ClientKind::Test => pb::ClientKind::Test,
        }
    }
}
