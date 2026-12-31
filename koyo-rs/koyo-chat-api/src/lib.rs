//! What the agent host and every client of it agree on (`docs/chat.md` 5.1): the values of its
//! chats (`model`, `requests`, `cli`, `moves` and the rest), their form on the wire (`convert`,
//! to and from `proto/koyo/chat/v1`, whose comments are the reference for each call), a blocking
//! client over one connection (`client`) and the calls it makes (`methods`), and the session the
//! app and the phone keep with a host, which connects again once a connection ended and tells
//! what it follows as it changes (`session`). An open thread's rows as they were last told are
//! `replica`'s; how a chat's timeline reads, `timeline`'s, `words`' and `work`'s; what a
//! list's row says goes on in a chat, `activity`'s; the pictures a chat has, `pictures`'; a file of
//! the host's kept on this device, `kept`'s; the harnesses its providers are, by name,
//! `harness`'. Nothing here draws, starts a host or knows its folder,
//! so a phone builds it as the app does; this machine's own host is `koyo-agent`'s.

pub mod activity;
pub mod cli;
pub mod client;
pub mod convert;
pub mod details;
pub mod events;
pub mod failure;
pub mod harness;
pub mod ids;
pub mod kept;
pub mod limits;
pub mod methods;
pub mod model;
pub mod moves;
pub mod pictures;
pub mod progress;
mod providers;
pub mod replica;
pub mod requests;
pub mod seen;
pub mod session;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod summary;
pub mod swarm;
pub mod timeline;
pub mod verbosity;
pub mod words;
pub mod work;

/// The host's version (`docs/chat.md` C9), its build's: the number in the file the host takes
/// its own from, which is a JSON value and a Rust literal both, so an app and the host built
/// beside it can't say two versions. The host writes it beside its socket before it listens, as
/// the daemons write theirs (`koyo_daemon::claim`), which the app reads before it says a word to
/// it.
pub const HOST_VERSION: u32 = include!(concat!(
    env!("KOYO_CHECKOUT"),
    "/koyo-js/koyo-agent-host/src/protocol/host-version.json"
));

/// The most bytes a piece of an attachment holds, written to the host or read back: 4 MiB. The
/// host's (`koyo-js/koyo-agent-host/src/protocol/model.ts`) is the same.
pub const ATTACHMENT_PIECE_BYTES: usize = 4 * 1024 * 1024;
