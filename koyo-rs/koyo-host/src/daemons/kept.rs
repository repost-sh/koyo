//! What each of the four daemons is called in a sentence, and the version of it this build runs.

use super::{All, Kept};

impl All {
    /// What a sentence calls `daemon`.
    pub fn name(daemon: Kept) -> &'static str {
        match daemon {
            Kept::Terminals => "the terminal daemon",
            Kept::Chats => "the agent host",
            Kept::Workspace => "the workspace service",
            Kept::Gateway => "the gateway",
        }
    }

    /// The version of `daemon` this build runs, as it writes beside its socket: one running of
    /// another is of another build, which this build's clients don't speak to.
    pub fn version(daemon: Kept) -> u32 {
        match daemon {
            Kept::Terminals => koyo_term_control::DAEMON_VERSION,
            Kept::Chats => koyo_agent::HOST_VERSION,
            Kept::Workspace => koyo_workspace_control::DAEMON_VERSION,
            Kept::Gateway => koyo_gateway_control::local::DAEMON_VERSION,
        }
    }
}
