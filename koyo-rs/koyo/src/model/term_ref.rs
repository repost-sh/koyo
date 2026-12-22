//! A terminal as the window knows it: by its host and the handle that host's daemon gave it as
//! it opened. The same handle on two hosts is two terminals (`docs/remote.md` 6.1).

use koyo_term_control::Handle;

use crate::place::HostId;

/// A terminal, by its host and its handle in that host's daemon.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TermRef {
    pub host: HostId,
    pub handle: Handle,
}
