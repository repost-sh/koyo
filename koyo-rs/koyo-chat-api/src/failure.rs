//! Why the host refused a call: a code each client acts on, what went wrong as a person reads
//! it, and whether asking again may go otherwise. On the wire it's a status of gRPC's own code
//! with a `Failure` among its details (`convert::failure`).

use std::fmt;

/// Why the host refused a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: Code,
    /// What went wrong, as a person reads it.
    pub message: String,
    /// Whether asking again may go otherwise.
    pub retryable: bool,
}

impl Failure {
    pub fn new(code: Code, message: impl Into<String>) -> Failure {
        Failure {
            code,
            message: message.into(),
            retryable: false,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// What kind of refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    /// What the call gives doesn't read.
    BadRequest,
    /// The chat named isn't the host's.
    ThreadNotFound,
    /// The turn named isn't the chat's.
    RunNotFound,
    /// The request named isn't the chat's, or waits no more.
    RequestNotFound,
    /// What else the call names isn't there.
    NotFound,
    /// What the call asks clashes with what is.
    Conflict,
    /// The provider can't run, or can't do what's asked.
    ProviderUnavailable,
    /// No app on a Mac acts for the chat.
    AppNotRunning,
    /// The caller may not ask it.
    NotAllowed,
    /// The host failed; its log says why.
    Internal,
}
