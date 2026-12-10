//! How a member's link stands, from what the connections to its followed services last did.

use crate::checklist::{Line, Mark};

/// How a member's link stands, as the connections to its followed services last went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Online,
    Reconnecting,
    Offline,
}

impl Link {
    /// What a worktree's row in the sidebar says after its host's name, and its tabs after their
    /// titles: nothing while it's online; "Reconnecting" beside a spinner while it's being
    /// reached again; "Offline".
    pub fn said(self) -> Option<Line> {
        match self {
            Link::Online => None,
            Link::Reconnecting => Some(Line::marked(Mark::Working, "Reconnecting")),
            Link::Offline => Some(Line::said("Offline")),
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
