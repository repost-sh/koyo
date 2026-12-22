//! An update: what a member asks a host to update to, the artifacts an update to a Linux host
//! fetches, and what the host says of it as it takes it, each step and how it ended.

use koyo_proto::pool::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use super::known;
use crate::update::{Artifact, Daemon, Heard, Outcome, Request, Step, Terminal};

impl From<Terminal> for pb::Terminal {
    fn from(terminal: Terminal) -> Self {
        pb::Terminal {
            name: terminal.title,
            folder: terminal.folder,
        }
    }
}

impl From<pb::Terminal> for Terminal {
    fn from(terminal: pb::Terminal) -> Self {
        Terminal {
            title: terminal.name,
            folder: terminal.folder,
        }
    }
}

said_as!(Artifact { target; address; sha256; bytes } in Artifact);

impl From<Request> for pb::UpdateRequest {
    fn from(request: Request) -> Self {
        pb::UpdateRequest {
            build: Some(request.build.into()),
            artifacts: request.artifacts.into_iter().map(Into::into).collect(),
            end_terminals: request.end_terminals,
        }
    }
}

impl TryFrom<pb::UpdateRequest> for Request {
    type Error = Invalid;

    fn try_from(request: pb::UpdateRequest) -> Result<Self, Invalid> {
        Ok(Request {
            build: required(request.build, "the build to update to")?.try_into()?,
            artifacts: (request.artifacts.into_iter())
                .map(Artifact::try_from)
                .collect::<Result<_, _>>()?,
            end_terminals: request.end_terminals,
        })
    }
}

impl From<Daemon> for pb::Daemon {
    fn from(daemon: Daemon) -> Self {
        match daemon {
            Daemon::Terminals => pb::Daemon::Terminals,
            Daemon::Chats => pb::Daemon::Chats,
            Daemon::Workspace => pb::Daemon::Workspace,
            Daemon::Gateway => pb::Daemon::Gateway,
        }
    }
}

/// The daemon the wire numbers `number`.
fn daemon(number: i32) -> Result<Daemon, Invalid> {
    known(number, "the daemon", |number| {
        match pb::Daemon::try_from(number).ok()? {
            pb::Daemon::Terminals => Some(Daemon::Terminals),
            pb::Daemon::Chats => Some(Daemon::Chats),
            pb::Daemon::Workspace => Some(Daemon::Workspace),
            pb::Daemon::Gateway => Some(Daemon::Gateway),
            pb::Daemon::Unspecified => None,
        }
    })
}

impl From<Step> for pb::Step {
    fn from(step: Step) -> Self {
        use pb::step::{Kind, Plain};
        let plain = |plain: Plain| Kind::Plain(plain.into());
        let kind = match step {
            Step::Downloading { received, of } => {
                Kind::Downloading(pb::Downloading { received, of })
            }
            Step::Checking => plain(Plain::Checking),
            Step::Unpacking => plain(Plain::Unpacking),
            Step::Installing => plain(Plain::Installing),
            Step::Installed => plain(Plain::Installed),
            Step::Restarting(daemon) => Kind::Restarting(pb::Daemon::from(daemon).into()),
        };
        pb::Step { kind: Some(kind) }
    }
}

impl TryFrom<pb::Step> for Step {
    type Error = Invalid;

    fn try_from(step: pb::Step) -> Result<Self, Invalid> {
        use pb::step::{Kind, Plain};
        Ok(match required(step.kind, "the step")? {
            Kind::Downloading(pb::Downloading { received, of }) => {
                Step::Downloading { received, of }
            }
            Kind::Plain(number) => known(number, "the step", |number| {
                match Plain::try_from(number).ok()? {
                    Plain::Checking => Some(Step::Checking),
                    Plain::Unpacking => Some(Step::Unpacking),
                    Plain::Installing => Some(Step::Installing),
                    Plain::Installed => Some(Step::Installed),
                    Plain::Unspecified => None,
                }
            })?,
            Kind::Restarting(number) => Step::Restarting(daemon(number)?),
        })
    }
}

impl From<Outcome> for pb::Outcome {
    fn from(outcome: Outcome) -> Self {
        use pb::outcome::{Kind, Plain};
        let kind = match outcome {
            Outcome::Updated => Kind::Plain(Plain::Updated.into()),
            Outcome::Current => Kind::Plain(Plain::Current.into()),
            Outcome::Held { terminals, chats } => Kind::Held(pb::Held {
                terminals: terminals.into_iter().map(Into::into).collect(),
                chats,
            }),
            Outcome::Failed(why) => Kind::Failed(why),
        };
        pb::Outcome { kind: Some(kind) }
    }
}

impl TryFrom<pb::Outcome> for Outcome {
    type Error = Invalid;

    fn try_from(outcome: pb::Outcome) -> Result<Self, Invalid> {
        use pb::outcome::{Kind, Plain};
        Ok(match required(outcome.kind, "how the update ended")? {
            Kind::Plain(number) => known(
                number,
                "the update's end",
                |number| match Plain::try_from(number).ok()? {
                    Plain::Updated => Some(Outcome::Updated),
                    Plain::Current => Some(Outcome::Current),
                    Plain::Unspecified => None,
                },
            )?,
            Kind::Held(held) => Outcome::Held {
                terminals: (held.terminals.into_iter())
                    .map(Terminal::try_from)
                    .collect::<Result<_, _>>()?,
                chats: held.chats,
            },
            Kind::Failed(why) => Outcome::Failed(why),
        })
    }
}

impl TryFrom<pb::UpdateResponse> for Heard {
    type Error = Invalid;

    fn try_from(said: pb::UpdateResponse) -> Result<Self, Invalid> {
        use pb::update_response::Kind;
        Ok(
            match required(said.kind, "what the host said of the update")? {
                Kind::Step(step) => Heard::Step(step.try_into()?),
                Kind::Ended(outcome) => Heard::Ended(outcome.try_into()?),
            },
        )
    }
}
