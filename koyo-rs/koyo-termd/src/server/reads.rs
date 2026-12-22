//! What a client reads of the host through its session rather than from the host's files: a
//! terminal's logs. A client on another machine has none of these files, and the app's own is
//! answered the same.

use koyo_term_control::{ErrorCode, Handle, LogFrom, LogKind, LogRead, ProtocolError};

use super::Daemon;
use crate::journal;
use crate::resolve::{Terminal, no_terminal};

/// The most a log read returns at once, well within a message.
const READ_LIMIT: u32 = 8 << 20;

impl Daemon {
    pub(super) fn read_log(
        &self,
        terminal: &Terminal,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    ) -> Result<LogRead, ProtocolError> {
        let handle = terminal.handle();
        self.known(handle)?;
        let path = self.dir.journal(handle, kind);
        let max = max_bytes.min(READ_LIMIT) as usize;
        journal::read(&path, from, max)
            .map_err(|error| internal(&format!("couldn't read the {kind:?} log: {error}")))
    }

    /// Whether the daemon has terminal `handle`, running or remembered.
    fn known(&self, handle: &Handle) -> Result<(), ProtocolError> {
        match self.record(handle) {
            Some(_) => Ok(()),
            None => Err(no_terminal(handle)),
        }
    }
}

fn internal(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}
