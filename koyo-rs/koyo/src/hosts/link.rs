//! How a member's link stands (`docs/hosts.md` 6.1), from what the connections to its followed
//! services last did.

/// How a member's link stands, as the connections to its followed services last went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Online,
    Reconnecting,
    Offline,
}

impl Link {
    /// What a worktree's row in the sidebar says after its host's name (`docs/hosts.md` 6.1):
    /// nothing while it's online.
    pub fn label(self) -> Option<&'static str> {
        match self {
            Link::Online => None,
            Link::Reconnecting => Some("Reconnecting…"),
            Link::Offline => Some("Offline"),
        }
    }
}

/// What the connection to a followed service last did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It answered on a connection open now.
    Up,
    /// The connection ended.
    Ended,
    /// An attempt to reach it failed.
    Failed,
}
