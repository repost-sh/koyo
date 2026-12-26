//! When a person read a chat, which every device of theirs shares: what their coming back to it is
//! told, and what its timeline marks as unread (`crate::timeline`).

use koyo_proto::chat::v1 as pb;
use koyo_rpc::call::Invalid;
use serde::{Deserialize, Serialize};

use crate::client::Answer;
use crate::ids::Time;

/// When a person read a thread, as its host noted it, and when they last had, on any device: what's
/// new to them was said in between.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub before: Option<Time>,
    pub at: Time,
}

impl TryFrom<pb::MarkThreadReadResponse> for Answer<Seen> {
    type Error = Invalid;

    fn try_from(wire: pb::MarkThreadReadResponse) -> Result<Self, Invalid> {
        Ok(Answer::of(Seen {
            before: wire.before.map(Time),
            at: Time(wire.at),
        }))
    }
}

impl From<Seen> for pb::MarkThreadReadResponse {
    fn from(seen: Seen) -> Self {
        pb::MarkThreadReadResponse {
            before: seen.before.map(|time| time.0),
            at: seen.at.0,
        }
    }
}
