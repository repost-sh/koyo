//! A terminal as a client of the daemon runs it, drawing nothing: the client of a daemon, which
//! attaches a terminal for each view on a stream of the view's own and hands the view what the
//! session hears of it, and the VT thread, which reads both, keeps the terminal's engine and
//! publishes its frames. The Mac's view paints those frames with GPUI (`koyo-term`), a phone's
//! with its own renderer; both reach the daemon however they do (`koyo_rpc::channel`), and only
//! the app's own daemon is started or stopped (`koyo_term::OwnTerminals`).

pub mod client;
pub mod keys;
#[cfg(any(test, feature = "test-host"))]
pub mod test_host;
pub mod vt;

pub use client::{Attachment, Connect, Connector, Feed, Notice, Presence, Stream, TermClient};
pub use keys::OwnedKey;
pub use vt::{Colors, Command, Update, Vt};
