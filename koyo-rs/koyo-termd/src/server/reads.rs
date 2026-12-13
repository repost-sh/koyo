//! What a client reads of the host through its connection rather than from the host's files
//! (`docs/remote.md` 6.6): a terminal's logs and screenshots, and the daemon's diagnostics. A
//! client on another machine has none of these files, and the app's own is answered the same.

use std::path::{Component, Path};

use koyo_term_control::{
    DAEMON_VERSION, Diagnostics, ErrorCode, Handle, LogFrom, LogKind, MAX_PAYLOAD, PROTOCOL,
    ProtocolError, ResponseBody,
};

use super::Daemon;
use crate::journal;
use crate::resolve::Terminal;

/// The most a log read returns at once, well within a frame.
const READ_LIMIT: u32 = 8 << 20;
/// The largest screenshot a frame carries, with room for the rest of the response.
const SCREENSHOT_LIMIT: u64 = (MAX_PAYLOAD - (64 << 10)) as u64;

impl Daemon {
    pub(super) fn read_log(
        &self,
        terminal: &Terminal,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    ) -> Result<ResponseBody, ProtocolError> {
        let handle = terminal.handle();
        self.known(handle)?;
        let path = self.dir.journal(handle, kind);
        let max = max_bytes.min(READ_LIMIT) as usize;
        journal::read(&path, from, max)
            .map(ResponseBody::Log)
            .map_err(|error| internal(&format!("couldn't read the {kind:?} log: {error}")))
    }

    /// The screenshot at `path` under the terminal's folder, as its screenshots log names it;
    /// a path that would leave the folder is refused.
    pub(super) fn read_screenshot(
        &self,
        terminal: &Terminal,
        path: &str,
    ) -> Result<ResponseBody, ProtocolError> {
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
                "{path} is {len} bytes, more than a frame carries"
            )));
        }
        let bytes = std::fs::read(&file)
            .map_err(|error| internal(&format!("couldn't read {path}: {error}")))?;
        Ok(ResponseBody::Screenshot { bytes })
    }

    /// What the daemon is and how it fares, with the newest whole lines of its log among its
    /// last `log_bytes`; a daemon that logs to its terminal, run in the foreground, has none.
    pub(super) fn diagnostics(&self, log_bytes: u32) -> Result<ResponseBody, ProtocolError> {
        let bytes = log_bytes.min(READ_LIMIT);
        let log = journal::read(
            &self.dir.log(),
            LogFrom::Tail(u64::from(bytes)),
            bytes as usize,
        )
        .map_err(|error| internal(&format!("couldn't read the daemon's log: {error}")))?
        .lines;
        Ok(ResponseBody::Diagnostics(Box::new(Diagnostics {
            release: self.host.release.to_owned(),
            protocol: PROTOCOL,
            daemon_version: DAEMON_VERSION.to_string(),
            pid: std::process::id(),
            started_ms: self.started_ms,
            clients: self.clients.lock().len() as u32,
            terminals: self.registry.lock().iter().count() as u32,
            environment_error: self.host.environment_error(),
            log,
        })))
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
