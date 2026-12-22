//! A wait as the wire says it, and how it ended.

use std::time::Duration;

use koyo_proto::term::v1 as pb;

use super::{Invalid, required};
use crate::catalog::args::WaitFor;
use crate::protocol::{ScreenMatch, WaitRequest, Waited};
use crate::ulid::Handle;

impl From<WaitFor> for pb::WaitFor {
    fn from(until: WaitFor) -> Self {
        match until {
            WaitFor::Running => pb::WaitFor::Running,
            WaitFor::Exited => pb::WaitFor::Exited,
            WaitFor::NeedsInput => pb::WaitFor::NeedsInput,
            WaitFor::Quiet => pb::WaitFor::Quiet,
            WaitFor::Prompt => pb::WaitFor::Prompt,
            WaitFor::Text => pb::WaitFor::Text,
            WaitFor::Gone => pb::WaitFor::Gone,
            WaitFor::Stable => pb::WaitFor::Stable,
        }
    }
}

/// What a wait waits for, as the wire numbers it.
fn wait_for(number: i32) -> Result<WaitFor, Invalid> {
    Ok(match pb::WaitFor::try_from(number) {
        Ok(pb::WaitFor::Running) => WaitFor::Running,
        Ok(pb::WaitFor::Exited) => WaitFor::Exited,
        Ok(pb::WaitFor::NeedsInput) => WaitFor::NeedsInput,
        Ok(pb::WaitFor::Quiet) => WaitFor::Quiet,
        Ok(pb::WaitFor::Prompt) => WaitFor::Prompt,
        Ok(pb::WaitFor::Text) => WaitFor::Text,
        Ok(pb::WaitFor::Gone) => WaitFor::Gone,
        Ok(pb::WaitFor::Stable) => WaitFor::Stable,
        Ok(pb::WaitFor::Unspecified) | Err(_) => {
            return Err(Invalid(format!("nothing to wait for: {number}")));
        }
    })
}

/// A count the wire says in 32 bits.
fn narrow(count: u128) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// A row or a column the wire says in 32 bits, as an index here.
fn index(number: u32) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

impl From<&WaitRequest> for pb::WaitRequest {
    fn from(wait: &WaitRequest) -> Self {
        pb::WaitRequest {
            handle: wait.handle.0.clone(),
            until: pb::WaitFor::from(wait.until).into(),
            pattern: wait.pattern.clone(),
            stable_ms: narrow(wait.stable.as_millis()),
            timeout_ms: narrow(wait.timeout.as_millis()),
            after_input: wait.after_input,
        }
    }
}

impl TryFrom<pb::WaitRequest> for WaitRequest {
    type Error = Invalid;

    fn try_from(wait: pb::WaitRequest) -> Result<Self, Invalid> {
        Ok(WaitRequest {
            handle: Handle(wait.handle),
            until: wait_for(wait.until)?,
            pattern: wait.pattern,
            stable: Duration::from_millis(wait.stable_ms.into()),
            timeout: Duration::from_millis(wait.timeout_ms.into()),
            after_input: wait.after_input,
        })
    }
}

impl From<Waited> for pb::WaitResponse {
    fn from(waited: Waited) -> Self {
        pb::WaitResponse {
            met: waited.met,
            elapsed_ms: waited.elapsed_ms,
            terminal: Some(waited.record.into()),
            closed_ms: waited.closed_ms,
            found: waited.found.map(|found| pb::ScreenMatch {
                row: narrow(found.row as u128),
                col: narrow(found.col as u128),
                text: found.text,
            }),
            saw_running: waited.saw_running,
        }
    }
}

impl TryFrom<pb::WaitResponse> for Waited {
    type Error = Invalid;

    fn try_from(waited: pb::WaitResponse) -> Result<Self, Invalid> {
        Ok(Waited {
            met: waited.met,
            elapsed_ms: waited.elapsed_ms,
            record: required(waited.terminal, "terminal")?.try_into()?,
            closed_ms: waited.closed_ms,
            found: waited.found.map(|found| ScreenMatch {
                row: index(found.row),
                col: index(found.col),
                text: found.text,
            }),
            saw_running: waited.saw_running,
        })
    }
}
