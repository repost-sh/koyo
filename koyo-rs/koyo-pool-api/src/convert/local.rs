//! What a gateway says of itself to its machine's processes, `koyo_proto::gateway::v1`: its
//! status, the members, the codes, its feed, what a join came to and the changes to the records a
//! process follows.

use std::time::Duration;

use koyo_proto::gateway::v1 as gw;
use koyo_proto::pool::v1 as pb;
use koyo_rpc::call::{Invalid, required};

use super::pool::system;
use super::{address, device, key_bytes, known};
use crate::local::{
    Admitted, Code, CodeId, Followed, JoinedPool, Listening, Member, Snapshot, Status,
};
use crate::records::{Key, Record};

impl From<Listening> for gw::Listening {
    fn from(listening: Listening) -> Self {
        use gw::listening::{Kind, Plain};
        let kind = match listening {
            Listening::At(addresses) => Kind::At(gw::Addresses {
                addresses: addresses.iter().map(ToString::to_string).collect(),
            }),
            Listening::Absent => Kind::Plain(Plain::Absent.into()),
            Listening::Off => Kind::Plain(Plain::Off.into()),
            Listening::Failed(why) => Kind::Failed(why),
        };
        gw::Listening { kind: Some(kind) }
    }
}

impl TryFrom<gw::Listening> for Listening {
    type Error = Invalid;

    fn try_from(listening: gw::Listening) -> Result<Self, Invalid> {
        use gw::listening::{Kind, Plain};
        Ok(
            match required(listening.kind, "where the gateway listens")? {
                Kind::At(at) => Listening::At(
                    (at.addresses.iter())
                        .map(|text| address(text))
                        .collect::<Result<_, _>>()?,
                ),
                Kind::Plain(number) => {
                    known(
                        number,
                        "where the gateway listens",
                        |number| match Plain::try_from(number).ok()? {
                            Plain::Absent => Some(Listening::Absent),
                            Plain::Off => Some(Listening::Off),
                            Plain::Unspecified => None,
                        },
                    )?
                }
                Kind::Failed(why) => Listening::Failed(why),
            },
        )
    }
}

impl From<Status> for gw::Status {
    fn from(status: Status) -> Self {
        gw::Status {
            device: key_bytes(&status.device),
            name: status.name,
            listening: Some(status.listening.into()),
            stay_awake: status.stay_awake,
        }
    }
}

impl TryFrom<gw::Status> for Status {
    type Error = Invalid;

    fn try_from(status: gw::Status) -> Result<Self, Invalid> {
        Ok(Status {
            device: device(&status.device)?,
            name: status.name,
            listening: required(status.listening, "where the gateway listens")?.try_into()?,
            stay_awake: status.stay_awake,
        })
    }
}

impl From<Member> for gw::Member {
    fn from(member: Member) -> Self {
        gw::Member {
            device: key_bytes(&member.device),
            name: member.name,
            address: member.address.map(|address| address.to_string()),
            system: pb::System::from(member.system).into(),
            build: Some(member.build.into()),
            connected: member.connected,
            this_device: member.this_device,
        }
    }
}

impl TryFrom<gw::Member> for Member {
    type Error = Invalid;

    fn try_from(member: gw::Member) -> Result<Self, Invalid> {
        Ok(Member {
            device: device(&member.device)?,
            name: member.name,
            address: member.address.as_deref().map(address).transpose()?,
            system: system(member.system)?,
            build: required(member.build, "the member's build")?.try_into()?,
            connected: member.connected,
            this_device: member.this_device,
        })
    }
}

impl From<Admitted> for gw::Admitted {
    fn from(admitted: Admitted) -> Self {
        gw::Admitted {
            code: admitted.code.0,
            device: key_bytes(&admitted.device),
            joined: admitted.joined,
        }
    }
}

impl TryFrom<gw::Admitted> for Admitted {
    type Error = Invalid;

    fn try_from(admitted: gw::Admitted) -> Result<Self, Invalid> {
        Ok(Admitted {
            code: CodeId(admitted.code),
            device: device(&admitted.device)?,
            joined: admitted.joined,
        })
    }
}

impl From<Snapshot> for gw::FollowGatewayResponse {
    fn from(snapshot: Snapshot) -> Self {
        gw::FollowGatewayResponse {
            status: Some(snapshot.status.into()),
            members: snapshot.members.into_iter().map(Into::into).collect(),
            joins: snapshot.joins,
            admitted: snapshot.admitted.into_iter().map(Into::into).collect(),
            code: snapshot.code.map(|id| id.0),
        }
    }
}

impl TryFrom<gw::FollowGatewayResponse> for Snapshot {
    type Error = Invalid;

    fn try_from(snapshot: gw::FollowGatewayResponse) -> Result<Self, Invalid> {
        Ok(Snapshot {
            status: required(snapshot.status, "the gateway's status")?.try_into()?,
            members: (snapshot.members.into_iter())
                .map(Member::try_from)
                .collect::<Result<_, _>>()?,
            joins: snapshot.joins,
            admitted: (snapshot.admitted.into_iter())
                .map(Admitted::try_from)
                .collect::<Result<_, _>>()?,
            code: snapshot.code.map(CodeId),
        })
    }
}

impl From<Code> for gw::Code {
    fn from(code: Code) -> Self {
        gw::Code {
            id: code.id.0,
            address: code.address.to_string(),
            secret: code.secret.digits(),
            lifetime_ms: u64::try_from(code.lifetime.as_millis()).unwrap_or(u64::MAX),
        }
    }
}

impl TryFrom<gw::Code> for Code {
    type Error = Invalid;

    fn try_from(code: gw::Code) -> Result<Self, Invalid> {
        Ok(Code {
            id: CodeId(code.id),
            address: address(&code.address)?,
            secret: (code.secret.parse())
                .map_err(|error| Invalid(format!("the code's secret: {error}")))?,
            lifetime: Duration::from_millis(code.lifetime_ms),
        })
    }
}

impl From<JoinedPool> for gw::JoinPoolResponse {
    fn from(joined: JoinedPool) -> Self {
        gw::JoinPoolResponse {
            members: u32::try_from(joined.members).unwrap_or(u32::MAX),
            joined: joined.joined,
        }
    }
}

impl From<gw::JoinPoolResponse> for JoinedPool {
    fn from(joined: gw::JoinPoolResponse) -> Self {
        JoinedPool {
            members: usize::try_from(joined.members).unwrap_or(usize::MAX),
            joined: joined.joined,
        }
    }
}

impl From<Followed> for gw::FollowRecordsResponse {
    fn from(followed: Followed) -> Self {
        use gw::follow_records_response::Kind;
        let kind = match followed {
            Followed::Taken(records) => Kind::Taken(gw::Taken {
                records: records.into_iter().map(Into::into).collect(),
            }),
            Followed::Dropped(keys) => Kind::Dropped(gw::Dropped {
                keys: keys.into_iter().map(Into::into).collect(),
            }),
        };
        gw::FollowRecordsResponse { kind: Some(kind) }
    }
}

impl TryFrom<gw::FollowRecordsResponse> for Followed {
    type Error = Invalid;

    fn try_from(followed: gw::FollowRecordsResponse) -> Result<Self, Invalid> {
        use gw::follow_records_response::Kind;
        match followed.kind {
            Some(Kind::Taken(taken)) => (taken.records.into_iter())
                .map(Record::try_from)
                .collect::<Result<_, _>>()
                .map(Followed::Taken),
            Some(Kind::Dropped(dropped)) => (dropped.keys.into_iter())
                .map(Key::try_from)
                .collect::<Result<_, _>>()
                .map(Followed::Dropped),
            Some(Kind::Held(_)) => Err(Invalid(
                "records held came after the last page of them".to_owned(),
            )),
            None => Err(Invalid(
                "a change to the records that says nothing".to_owned(),
            )),
        }
    }
}
