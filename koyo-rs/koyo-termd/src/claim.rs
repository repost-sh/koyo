//! One daemon per user: its folder claimed as every daemon of the app's claims its own
//! (`koyo_daemon::claim`), and the running daemon's protocol and build written beside its
//! socket for clients that can't connect yet. `docs/terminals.md` 5.1.

use std::fs;
use std::io;

use koyo_daemon::Claimed;
use koyo_term_control::{DAEMON_VERSION, PROTOCOL, TermDir};

/// Takes the lock and the socket, or says which daemon has them, and writes the version
/// file, the daemon being of Koyo's `release`.
pub fn claim(dir: &TermDir, release: &str) -> io::Result<Claimed> {
    let claimed = koyo_daemon::claim(&dir.daemon(), "koyo-termd")?;
    fs::write(
        dir.version(),
        format!(
            "protocol {PROTOCOL}\ndaemon {DAEMON_VERSION}\nrelease {release}\nengine {}\n",
            koyo_term_engine::GHOSTTY_COMMIT
        ),
    )?;
    Ok(claimed)
}
