//! Of a client and a daemon whose protocols differ, the side that is behind and the release it
//! needs (`docs/remote.md` 5.5): every daemon's client tells it alike, whatever its protocol.

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Which side of a connection to a daemon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The one that connected.
    Client,
    /// The host the daemon runs on.
    Host,
}

/// Of two sides that speak different protocols, the one behind, and the release it needs: the
/// release of the side that is ahead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Behind {
    pub side: Side,
    pub needs: String,
}

impl Behind {
    /// Of a client that speaks `ours`, its protocol and its release, to a daemon that speaks
    /// `theirs`, the side behind; `None` when the two speak the same protocol.
    pub fn between(ours: (u32, &str), theirs: (u32, &str)) -> Option<Behind> {
        let (side, needs) = match ours.0.cmp(&theirs.0) {
            Ordering::Less => (Side::Client, theirs.1),
            Ordering::Greater => (Side::Host, ours.1),
            Ordering::Equal => return None,
        };
        Some(Behind {
            side,
            needs: needs.to_owned(),
        })
    }
}

impl fmt::Display for Behind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.side {
            Side::Client => write!(f, "Needs Koyo {} or later", self.needs),
            Side::Host => write!(f, "This host needs Koyo {} or later", self.needs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_behind_needs_the_release_of_the_side_ahead() {
        let host = (2, "1.9.0");
        let older = Behind::between((1, "1.8.0"), host).unwrap();
        assert_eq!((older.side, older.needs.as_str()), (Side::Client, "1.9.0"));
        assert_eq!(older.to_string(), "Needs Koyo 1.9.0 or later");
        let newer = Behind::between((3, "2.1.0"), host).unwrap();
        assert_eq!((newer.side, newer.needs.as_str()), (Side::Host, "2.1.0"));
        assert_eq!(newer.to_string(), "This host needs Koyo 2.1.0 or later");
        assert_eq!(Behind::between((2, "1.9.4"), host), None);
    }
}
