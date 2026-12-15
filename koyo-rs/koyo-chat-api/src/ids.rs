//! The ids of the host's records, each kind its own type so a run's id can't be passed where a
//! thread's is wanted. The host makes them (version 7 UUIDs, which sort as they were made);
//! the app only makes message ids, so a send it repeats is recognised (`docs/chat.md` 4.3.3).

use std::fmt;

use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident;)*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

ids! {
    ThreadId;
    RunId;
    ItemId;
    RequestId;
    /// The id the app gives a message it sends.
    MessageId;
    /// The id the app gives a chat that runs in a provider's own CLI, which its terminal is
    /// stamped with.
    CliChatId;
}

impl CliChatId {
    /// The id of a chat about to start.
    pub fn fresh() -> CliChatId {
        CliChatId(uuid::Uuid::now_v7().to_string())
    }

    /// `text` as a chat's id, when it's one as `fresh` writes them: a UUID in lowercase, its
    /// five groups dashed.
    pub fn parse(text: &str) -> Option<CliChatId> {
        let id = uuid::Uuid::try_parse(text).ok()?;
        (id.to_string() == text).then(|| CliChatId(text.to_owned()))
    }
}

impl MessageId {
    /// The id of a message about to be sent.
    pub fn fresh() -> MessageId {
        MessageId(uuid::Uuid::now_v7().to_string())
    }
}

/// A time as the host writes it: ISO 8601 in UTC, to the millisecond.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Time(pub String);
