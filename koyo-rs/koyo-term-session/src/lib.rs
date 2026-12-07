//! A terminal as a client of the daemon runs it, drawing nothing (`docs/terminals.md` 7.2,
//! steps 1 and 2): the client of a daemon, which hands each attached terminal's stream to that
//! terminal's VT thread, and the VT thread, which keeps the terminal's engine and publishes its
//! frames. The Mac's view paints those frames with GPUI (`koyo-term`), a phone's with its own
//! renderer; both reach the daemon however they do (`koyo_frame::Stream`), and only the app's
//! own daemon is started or stopped (`koyo_term::OwnTerminals`).

pub mod client;
pub mod keys;
#[cfg(any(test, feature = "test-host"))]
pub mod test_host;
pub mod vt;

pub use client::{Attachment, Connector, Notice, Presence, Stream, TermClient};
pub use keys::OwnedKey;
pub use vt::{Command, Update, Vt};
