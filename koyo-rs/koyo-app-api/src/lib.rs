//! App control's API, without a UI (`docs/app-control.md`): what an agent or a script can ask
//! the running window to do, and how the question gets there. It holds the [`Operation`] trait
//! and the registry that makes [`Command`] and the [`catalog`] from it, the [`Scope`]s a caller
//! is granted, the closed set of the app's refusals ([`ControlError`]) and a client's failures
//! ([`CallError`]), every operation's typed input and output under [`ops`], their messages of
//! `koyo.app.v1` ([`convert`]), its client ([`rpc`]), and, where the app runs (the `folder`
//! feature), the app's control folder and `koyo app` (`cli`).
//!
//! Adding an operation is its types in `ops/<domain>.rs`, its messages in `proto/koyo/app/v1`
//! and `convert`, and one line in the registry (`command.rs`).

pub mod accounts;
mod call_error;
#[cfg(feature = "folder")]
pub mod cli;
mod command;
pub mod convert;
mod error;
mod operation;
pub mod ops;
pub mod rpc;
mod schema;
mod scope;
pub mod session;
#[cfg(feature = "stand-in")]
pub mod stand_in;

pub use call_error::{APP_NOT_RUNNING, CallError};
#[cfg(feature = "folder")]
pub use cli::cli_main;
pub use command::{Command, Family, Keeps, PerOperation, Registered, Visit, catalog, info, infos};
pub use error::{ControlError, Details, ErrorCode};
pub use operation::{
    CONFIRM_TIMEOUT, Descriptor, Hints, Info, Operation, REQUEST_ID, REQUEST_ID_PATTERN,
    RequestId, confirmed, confirms, scopes, take_request_id, valid_tool_name,
};
pub use ops::app::{APP_LAUNCH, APP_LAUNCH_DESCRIPTION, APP_LAUNCH_TITLE};
pub use rpc::CALL_TIMEOUT;
pub use schema::object_schema;
pub use scope::Scope;
pub use session::{ClientInfo, Introduction, Look, Welcome};
