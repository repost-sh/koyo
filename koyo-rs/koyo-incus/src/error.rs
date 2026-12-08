//! What went wrong with a request to Incus: which request, and why, in Incus's words when it
//! gave any.

use std::fmt;
use std::io;

/// A request to Incus that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncusError {
    /// What the client was asked to do: "create instance fix-login", "push /home/koyo/.env".
    pub operation: String,
    pub cause: Cause,
}

/// Why a request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Incus refused the request, or the operation it started failed: Incus's code (the HTTP
    /// status of a refusal, 400 for a failed operation) and its message.
    Incus { code: u16, message: String },
    /// Incus's socket couldn't be reached, or the connection to it broke: what kind of failure
    /// the system said it was, and its words. A socket that isn't there is
    /// [`io::ErrorKind::NotFound`]; one the user may not open, [`io::ErrorKind::PermissionDenied`].
    Connection { kind: io::ErrorKind, detail: String },
    /// Incus's answer isn't what was asked for: not as its API describes it, or, for a file
    /// pulled, not a file.
    Answer(String),
}

impl IncusError {
    pub(crate) fn incus(operation: &str, code: u16, message: impl Into<String>) -> IncusError {
        IncusError {
            operation: operation.to_owned(),
            cause: Cause::Incus {
                code,
                message: message.into(),
            },
        }
    }

    pub(crate) fn connection(operation: &str, error: &io::Error) -> IncusError {
        IncusError {
            operation: operation.to_owned(),
            cause: Cause::Connection {
                kind: error.kind(),
                detail: error.to_string(),
            },
        }
    }

    pub(crate) fn answer(operation: &str, what: impl Into<String>) -> IncusError {
        IncusError {
            operation: operation.to_owned(),
            cause: Cause::Answer(what.into()),
        }
    }

    /// Whether Incus said what the request named doesn't exist.
    pub fn is_not_found(&self) -> bool {
        matches!(self.cause, Cause::Incus { code: 404, .. })
    }
}

impl fmt::Display for IncusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Incus { message, .. } => write!(f, "{}: {message}", self.operation),
            Cause::Connection { detail, .. } => {
                write!(f, "{}: Incus couldn't be reached: {detail}", self.operation)
            }
            Cause::Answer(what) => write!(f, "{}: Incus answered {what}", self.operation),
        }
    }
}

impl std::error::Error for IncusError {}
