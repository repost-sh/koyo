//! Where what a terminal runs reaches: in the terminal's place, the worktree's container for a
//! folder in one, or on the host the daemon runs on. A container's client, through its door, held
//! to the container's worktree, opens only what runs in its place.

use crate::protocol::Program;
use crate::terminal::TerminalRecord;

/// Where a program runs, which says who may ask for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramReach {
    /// In the terminal's place: here, or in the container its folder is in.
    Place,
    /// On the daemon's host, whatever place the terminal is of.
    Host,
}

impl Program {
    /// Where it runs: a shell, a command line, typed or not, a program or a process runs in its
    /// terminal's place, through `koyo container exec` in a container; a chat's CLI, `koyo
    /// cli-chat run`, runs on the host, which starts the CLI in the container itself.
    pub fn reach(&self) -> ProgramReach {
        match self {
            Program::Shell
            | Program::Line(_)
            | Program::Typed(_)
            | Program::Argv { .. }
            | Program::Process { .. } => ProgramReach::Place,
            Program::Chat(_) => ProgramReach::Host,
        }
    }
}

impl TerminalRecord {
    /// Where what it runs runs: the host for a chat's CLI, which only `Program::Chat` gives it;
    /// its place for anything else.
    pub fn reach(&self) -> ProgramReach {
        match &self.chat {
            Some(_) => ProgramReach::Host,
            None => ProgramReach::Place,
        }
    }
}
