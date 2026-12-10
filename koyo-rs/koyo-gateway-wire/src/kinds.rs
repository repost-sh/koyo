//! The kinds of record the devices of a pool write (`docs/hosts.md` 5.2), each declared once,
//! here, for every crate that writes or reads one, and the name of a kind's one record.

use crate::records::{KeyName, Kind};

/// The harnesses' files, the same on every device: one record each, named
/// `<harness>/<path under its folder>`.
pub const FILE: Kind = Kind::declared("file");

/// What each device has of each harness, and bringing it to the pool's version: one record each,
/// named `<device>/<harness>`.
pub const HARNESS: Kind = Kind::declared("harness");

/// The main machine each host follows: one record each, named `<host>`, whose value is the main
/// machine's device id, as its text.
pub const FOLLOWS: Kind = Kind::declared("follows");

/// The Claude accounts the pool knows: one record each, named `<email>/<organization>`.
pub const ACCOUNT: Kind = Kind::declared("account");

/// Each Claude account's last usage reading, named as its account.
pub const USAGE: Kind = Kind::declared("usage");

/// The Claude tokens each server was paired with, one for each account, which what the server
/// starts runs Claude on: one record each, named `<device>/<email>/<organization>`.
pub const CLAUDE_TOKEN: Kind = Kind::declared("claude-token");

/// The Claude account in use, one record, [`ACCOUNT_IN_USE_NAME`].
pub const ACCOUNT_IN_USE: Kind = Kind::declared("account-in-use");

/// The name of the one record of [`ACCOUNT_IN_USE`]: Claude's, as the harness is.
pub const ACCOUNT_IN_USE_NAME: KeyName = KeyName::declared("claude");
