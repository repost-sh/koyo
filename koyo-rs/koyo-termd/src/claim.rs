//! One daemon per user: its folder claimed as every daemon of the app's claims its own
//! (`koyo_daemon::claim`), its build written beside its socket before it listens, for a client
//! to read before it speaks to it (`OwnDaemon::connection`).

use std::io;

use koyo_daemon::Claimed;
use koyo_term_control::{DAEMON_VERSION, TermDir};

/// Takes the lock and the socket, or says which daemon has them, and writes the version
/// file, the daemon being of Koyo's `release`.
pub fn claim(dir: &TermDir, release: &str) -> io::Result<Claimed> {
    let build = format!(
        "daemon {DAEMON_VERSION}\nrelease {release}\nengine {}\n",
        koyo_term_engine::GHOSTTY_COMMIT
    );
    koyo_daemon::claim(&dir.daemon(), "koyo-termd", &build)
}
