//! The operations that read and wait: the screen or the stream,
//! input sent with its wait and read in one call, and waits on a terminal's state or screen.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Done, Executor, shape};
use crate::catalog::args::{ReadArgs, ReadMode, ReadSpec, SendArgs, WaitArgs, WaitFor, WaitSpec};
use crate::{
    ClientError, ErrorCode, Handle, LogKind, ProtocolError, SendRequest, StreamRead, WaitRequest,
    Waited,
};

/// How long a wait lasts unless it says, and the longest it may.
const TIMEOUT: Duration = Duration::from_secs(25);
const LONGEST: Duration = Duration::from_mins(10);
/// How long the screen holds still for `stable` unless the wait says.
const STABLE: Duration = Duration::from_millis(1500);

/// A wait for `until` as the daemon answered it, in the shapes the tools answer.
pub(super) struct Wait {
    until: WaitFor,
    waited: Waited,
}

impl Wait {
    /// What the terminal is called as the wait ended.
    pub(super) fn title(&self) -> &str {
        self.waited.record.display_title()
    }

    pub(super) fn json(&self) -> Value {
        let waited = &self.waited;
        let found = (waited.found.as_ref())
            .map(|found| json!({ "row": found.row, "col": found.col, "text": found.text }));
        json!({
            "met": waited.met,
            "condition": self.until,
            "elapsedMs": waited.elapsed_ms,
            "status": waited.record.status,
            "exit": waited.record.exit.as_ref().map(shape::exit),
            "closedAt": waited.closed_ms,
            "lastExit": waited.record.last_exit,
            "match": found,
        })
    }

    pub(super) fn words(&self) -> String {
        let condition = serde_json::to_value(self.until)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let waited = &self.waited;
        let met = if waited.met { "met" } else { "not met" };
        let mut words = format!("{condition} {met} after {} ms", waited.elapsed_ms);
        if let Some(exit) = &waited.record.exit {
            words = format!("{words}; the program {}", shape::ended(exit));
        }
        if waited.closed_ms.is_some() {
            words.push_str("; the terminal was closed");
        }
        words
    }
}

impl Executor {
    pub(super) fn read(&self, args: &ReadArgs) -> Result<Done, ProtocolError> {
        let (structured, summary) = self.read_spec(&args.terminal, args.spec())?;
        Ok(Done {
            structured,
            summary,
        })
    }

    pub(super) fn read_spec(
        &self,
        handle: &Handle,
        spec: ReadSpec,
    ) -> Result<(Value, String), ProtocolError> {
        match spec.mode.unwrap_or_default() {
            ReadMode::Screen => {
                let screen = Self::answer(self.connection.read_screen(handle))?;
                let cursor_line = (screen.cursor)
                    .and_then(|cursor| screen.lines.get(usize::from(cursor.row)))
                    .cloned();
                let mut state = (screen.exit.as_ref())
                    .map_or_else(|| screen.status.words().to_owned(), shape::ended);
                if screen.closed_ms.is_some() {
                    state.push_str(", closed");
                }
                let summary = format!(
                    "{}: {}×{}, {state}{}",
                    screen.title,
                    screen.cols,
                    screen.rows,
                    if screen.alt_screen {
                        ", full screen"
                    } else {
                        ""
                    }
                );
                let structured = json!({
                    "header": {
                        "title": screen.title,
                        "cols": screen.cols,
                        "rows": screen.rows,
                        "altScreen": screen.alt_screen,
                        "cursor": screen.cursor.map(|cursor| json!({
                            "row": cursor.row,
                            "col": cursor.col,
                            "visible": cursor.visible,
                        })),
                        "status": screen.status,
                        "exit": screen.exit.as_ref().map(shape::exit),
                        "closedAt": screen.closed_ms,
                    },
                    "lines": screen.lines,
                    "cursorLine": cursor_line,
                });
                Ok((structured, summary))
            }
            ReadMode::Stream => {
                let StreamRead {
                    text,
                    next,
                    oldest,
                    truncated,
                } = Self::answer(self.connection.read_stream(handle, spec.cursor, spec.limit))?;
                let summary = format!("{} bytes of output, up to cursor {next}", text.len());
                let structured = json!({
                    "text": text,
                    "nextCursor": next,
                    "oldestCursor": oldest,
                    "truncated": truncated,
                });
                Ok((structured, summary))
            }
        }
    }

    pub(super) fn send(&self, args: SendArgs) -> Result<Done, ProtocolError> {
        let handle = args.terminal;
        let request = SendRequest {
            handle: handle.clone(),
            text: args.text,
            paste: args.paste,
            keys: args.keys.unwrap_or_default(),
            enter: args.enter.unwrap_or(false),
        };
        let commands_before = self.log_len(&handle, LogKind::Commands)?;
        let bytes = self.claiming(&handle, || self.connection.send(&request))?;
        let then = args.then.unwrap_or_default();
        let waited = (then.wait.as_ref())
            .map(|spec| self.wait_for(&handle, spec, Some(commands_before)))
            .transpose()?;
        let submission = match &waited {
            Some(wait) => {
                let ran = wait.waited.saw_running
                    || self.log_len(&handle, LogKind::Commands)? > commands_before;
                Some(if ran { "observed" } else { "unobserved" })
            }
            None => None,
        };
        let read = (then.read)
            .map(|spec| self.read_spec(&handle, spec))
            .transpose()?;
        let now = self.record(&handle)?;
        let mut summary = format!("sent {bytes} bytes to {}", now.display_title());
        if let Some(wait) = &waited {
            summary = format!("{summary}; {}", wait.words());
        }
        Ok(Done {
            structured: json!({
                "bytes": bytes,
                "control": shape::control(&now.control, &self.actor),
                "submission": submission,
                "wait": waited.as_ref().map(Wait::json),
                "read": read.map(|(read, _)| read),
            }),
            summary,
        })
    }

    /// Makes `call`, which writes to `handle`: refused for needing control, a terminal no one
    /// holds is claimed, as one agent's claim never takes it from anyone, and the call made
    /// again.
    pub(super) fn claiming<T>(
        &self,
        handle: &Handle,
        call: impl Fn() -> Result<T, ClientError>,
    ) -> Result<T, ProtocolError> {
        match Self::answer(call()) {
            Err(error) if error.code == ErrorCode::ControlRequired => {
                Self::answer(self.connection.claim(handle))?;
                Self::answer(call())
            }
            answer => answer,
        }
    }

    pub(super) fn wait(&self, args: &WaitArgs) -> Result<Done, ProtocolError> {
        let handle = &args.terminal;
        let waited = self.wait_for(handle, &args.spec(), None)?;
        let read = (args.read)
            .map(|spec| self.read_spec(handle, spec))
            .transpose()?;
        let mut structured = waited.json();
        if let Some((read, _)) = read {
            structured["read"] = read;
        }
        Ok(Done {
            summary: format!("{}: {}", waited.title(), waited.words()),
            structured,
        })
    }

    /// Waits until `spec` holds or its time runs out, as the terminal's daemon looks for it.
    /// Right after input (`after_input`, the commands log's length before it), a wait for the
    /// prompt or quiet first sees the input taken: the program running, a command logged, or a
    /// moment gone by.
    pub(super) fn wait_for(
        &self,
        handle: &Handle,
        spec: &WaitSpec,
        after_input: Option<u64>,
    ) -> Result<Wait, ProtocolError> {
        let wait = WaitRequest {
            handle: handle.clone(),
            until: spec.until,
            pattern: spec.pattern.clone(),
            stable: spec.stable_ms.map_or(STABLE, Duration::from_millis),
            timeout: spec.timeout_ms.map_or(TIMEOUT, Duration::from_millis).min(LONGEST),
            after_input,
        };
        let waited = Self::answer(self.connection.wait(&wait))?;
        Ok(Wait {
            until: spec.until,
            waited,
        })
    }
}
