//! The app's side of the agent host (`docs/chat.md` 5.1): this machine's own host, which only
//! the app starts, replaces and stops (`own`), and reaching it (`client`), on top of what every
//! device speaks to a host (`koyo_chat_api`), re-exported here whole. Nothing here draws, so
//! all of it is tested without compiling the app.

pub mod client;
pub mod own;

pub use koyo_chat_api::{
    ATTACHMENT_PIECE_BYTES, HOST_VERSION, activity, cli, convert, details, events, failure,
    harness, ids, kept, limits, methods, model, moves, pictures, progress, replica, requests,
    session, swarm, timeline, verbosity, words, work,
};
