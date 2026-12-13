//! What a client reads of the host through its session rather than from the host's files: a
//! terminal's logs and screenshots, and the daemon's diagnostics. A client on another machine
//! has none of these files, and the app's own is answered the same.

use std::path::{Component, Path};

use koyo_term_control::client::MAX_MESSAGE;
use koyo_term_control::{
    DAEMON_VERSION, Diagnostics, ErrorCode, Handle, LogFrom, LogKind, LogRead, ProtocolError,
};

use super::Daemon;
use crate::journal;
use crate::resolve::Terminal;

/// The most a log read returns at once, well within a message.
const READ_LIMIT: u32 = 8 << 20;
/// The largest screenshot a message carries, with room for the rest of the response.
const SCREENSHOT_LIMIT: u64 = (MAX_MESSAGE - (64 << 10)) as u64;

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

    /// The screenshot at `path` under the terminal's folder, as its screenshots log names it;
    /// a path that would leave the folder is refused.
    pub(super) fn read_screenshot(
        &self,
        terminal: &Terminal,
        path: &str,
    ) -> Result<Vec<u8>, ProtocolError> {
        let handle = terminal.handle();
        self.known(handle)?;
        let within = Path::new(path);
        let inside = within.components().next().is_some()
            && (within.components()).all(|part| matches!(part, Component::Normal(_)));
        if !inside {
            return Err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("{path} isn't a screenshot of the terminal's: name one its log gives"),
            ));
        }
        let file = self.dir.terminal(handle).join(within);
        let len = std::fs::metadata(&file)
            .map_err(|error| {
                ProtocolError::new(
                    ErrorCode::InvalidArgument,
                    format!("no screenshot {path}: {error}"),
                )
            })?
            .len();
        if len > SCREENSHOT_LIMIT {
            return Err(internal(&format!(
                "{path} is {len} bytes, more than a message carries"
            )));
        }
        std::fs::read(&file).map_err(|error| internal(&format!("couldn't read {path}: {error}")))
    }

    /// What the daemon is and how it fares, with the newest whole lines of its log among its
    /// last `log_bytes`; a daemon that logs to its terminal, run in the foreground, has none.
    pub(super) fn diagnostics(&self, log_bytes: u32) -> Result<Diagnostics, ProtocolError> {
        let bytes = log_bytes.min(READ_LIMIT);
        let log = journal::read(
            &self.dir.log(),
            LogFrom::Tail(u64::from(bytes)),
            bytes as usize,
        )
        .map_err(|error| internal(&format!("couldn't read the daemon's log: {error}")))?
        .lines;
        Ok(Diagnostics {
            release: self.host.release.to_owned(),
            daemon_version: DAEMON_VERSION,
            pid: std::process::id(),
            started_ms: self.started_ms,
            sessions: self.clients.lock().len() as u32,
            terminals: self.registry.lock().iter().count() as u32,
            environment_error: self.host.environment_error(),
            log,
        })
    }

    /// Whether the daemon has terminal `handle`, running or remembered.
    fn known(&self, handle: &Handle) -> Result<(), ProtocolError> {
        match self.record(handle) {
            Some(_) => Ok(()),
            None => Err(not_found(&format!("no terminal {handle}"))),
        }
    }
}

fn internal(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

fn not_found(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::TerminalNotFound, message)
}
