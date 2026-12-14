//! Why a call of the app failed, as its client has it: the app refused it, no app answered to be
//! asked, or the app that answered is another build, which lacks the call. Only a client finds
//! the last two; the app never says them, so they're no code of the app's refusals
//! ([`ErrorCode`]) and never go on the wire. All read alike in a tool's result and on the command
//! line: `{ code, message, retryable, details? }`, another build's as `unsupported`.

use std::fmt;

use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use crate::{ControlError, ErrorCode};

/// Why a call of the app failed.
#[derive(Clone, Debug, PartialEq)]
pub enum CallError {
    /// The app refused it.
    Refused(ControlError),
    /// No Koyo answered for this data folder: none runs, or the one asked went away before it
    /// answered, when the call may or may not have taken effect. The same call may succeed
    /// once the app runs.
    AppNotRunning {
        /// A sentence for whoever reads the tool result.
        message: String,
    },
    /// The Koyo that answered is another build, which lacks the call (it answered
    /// `UNIMPLEMENTED`): one side is behind the other, and is updated.
    OtherBuild,
}

/// The code `AppNotRunning` goes by in a tool's result.
pub const APP_NOT_RUNNING: &str = "app_not_running";

/// What `OtherBuild` says.
const OTHER_BUILD: &str =
    "The Koyo that runs is another build, which can't do this; update it or start this one.";

impl CallError {
    /// Nothing answers on the control socket.
    pub fn app_not_running() -> CallError {
        CallError::AppNotRunning {
            message: "Koyo isn't running for this data folder. Open the app (or call app_launch) and try again.".to_owned(),
        }
    }

    /// The app couldn't be reached for `why`: a pipe to it that couldn't open, as when another
    /// machine's gateway said it runs no app.
    pub fn unreached(why: &impl fmt::Display) -> CallError {
        CallError::AppNotRunning {
            message: format!("Koyo's app couldn't be reached: {why}."),
        }
    }

    /// The app closed the connection while a call waited for its answer. The call may or may
    /// not have taken effect, which the message says; repeating it is safe for a read or a
    /// call with a `requestId`.
    pub fn connection_lost() -> CallError {
        CallError::AppNotRunning {
            message: "Koyo closed the control connection before answering, so the call may or may not have taken effect. Check the current state before repeating a change; a call with a requestId can be repeated safely.".to_owned(),
        }
    }

    /// The code it goes by in a tool's result.
    pub fn code(&self) -> &'static str {
        match self {
            CallError::Refused(error) => error.code.id(),
            CallError::AppNotRunning { .. } => APP_NOT_RUNNING,
            CallError::OtherBuild => ErrorCode::Unsupported.id(),
        }
    }

    /// The app's refusal's code, when it refused.
    pub fn refusal(&self) -> Option<ErrorCode> {
        match self {
            CallError::Refused(error) => Some(error.code),
            CallError::AppNotRunning { .. } | CallError::OtherBuild => None,
        }
    }

    /// Its sentence.
    pub fn message(&self) -> &str {
        match self {
            CallError::Refused(error) => &error.message,
            CallError::AppNotRunning { message } => message,
            CallError::OtherBuild => OTHER_BUILD,
        }
    }

    /// Whether the same call may succeed later.
    pub fn retryable(&self) -> bool {
        match self {
            CallError::Refused(error) => error.retryable,
            CallError::AppNotRunning { .. } => true,
            CallError::OtherBuild => false,
        }
    }

    /// It as a tool's result carries it: `{ code, message, retryable, details? }`.
    pub fn value(&self) -> Value {
        match self {
            CallError::Refused(error) => json!(error),
            CallError::AppNotRunning { .. } | CallError::OtherBuild => json!({
                "code": self.code(),
                "message": self.message(),
                "retryable": self.retryable(),
            }),
        }
    }

    /// It as the command line prints it and an MCP relay may wrap it: `{"error": {…}}`.
    pub fn envelope(&self) -> Value {
        json!({ "error": self.value() })
    }
}

impl From<ControlError> for CallError {
    fn from(error: ControlError) -> Self {
        CallError::Refused(error)
    }
}

impl Serialize for CallError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.value().serialize(serializer)
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for CallError {}
