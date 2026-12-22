//! What's asked of a terminal's session once it has none: closed a moment ago, answered from what
//! it left (`closed`), as is what was still in its queue as it closed; its program gone with a
//! daemon before, a screen read from the screen it kept and a wait at once from it, and all else
//! refused as ended, to run again.

use koyo_term_control::{ErrorCode, Handle, ProtocolError, TerminalRecord};

use super::{Daemon, Found, closed, no_longer_kept};
use crate::resolve::no_terminal;
use crate::route::OnTerminal;
use crate::session::{Cmd, kept_screen, waited_at_once};

impl Daemon {
    /// Answers `cmd` of the terminal `handle`, which has no session, as the terminal is now.
    pub fn without_session(&self, handle: &Handle, cmd: Cmd) {
        match self.find(handle) {
            Found::Closed(remains) => closed::answer(handle, &remains, OnTerminal::Session(cmd)),
            Found::Open(summary) => self.sessionless(&summary.record, cmd),
            Found::Gone => cmd.refuse(no_longer_kept(handle)),
            Found::Unknown => cmd.refuse(no_terminal(handle)),
        }
    }

    /// Answers `cmd` of `record`'s terminal, whose program ended with the daemon it ran under.
    fn sessionless(&self, record: &TerminalRecord, cmd: Cmd) {
        let ended = ProtocolError::new(
            ErrorCode::Exited,
            "the terminal's program ended with the daemon it ran under; run it again with respawn",
        );
        let kept = || kept_screen(&self.dir.terminal(&record.handle), record);
        match cmd {
            Cmd::ReadScreen { reply } => match kept() {
                Some((screen, _offset)) => reply.ok(screen),
                None => reply.err(ended),
            },
            Cmd::Wait { reply, wait } => {
                let screen = kept().map(|(screen, _offset)| screen);
                let lines = screen.as_ref().map(|screen| screen.lines.as_slice());
                reply.send(waited_at_once(&wait, record, lines, None));
            }
            other => other.refuse(ended),
        }
    }
}
