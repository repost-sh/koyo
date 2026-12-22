//! A test host's daemons, ended as its test ends: every terminal its terminal daemon holds ended
//! for good with the daemon, then its other daemons stopped. The tests' hosts and the phone's
//! (`examples/phone_host`) all end theirs here, so none leaves a terminal running.

use koyo_daemon::DaemonDir;
use koyo_host::daemons::All;
use koyo_term_control::{ClientKind, Hello, OwnDaemon, TermDir};

/// Ends every terminal of the terminal daemon in `terminals` for good, each program and the
/// holder that keeps it, and then the daemon, as the app's quit does with its terminals stopped
/// (`OwnDaemon::end`): a daemon only stopped leaves them to their holders, for the daemon started
/// next to take back.
pub fn end_terminals(terminals: &TermDir) {
    let hello = Hello::new(ClientKind::App, "test host", env!("CARGO_PKG_VERSION"));
    let _ = OwnDaemon::end(terminals, &hello);
}

/// Ends what the host's daemons `daemons` run: its terminals, as [`end_terminals`] ends them,
/// then its gateway, its workspace service and its agent host, the one in `agents`.
pub fn end_all(daemons: &All, agents: &DaemonDir) {
    end_terminals(&daemons.terminals());
    for daemon in [daemons.gateway().dir(), daemons.workspace().dir(), agents] {
        let _ = koyo_daemon::stop(daemon, |_| false);
    }
}
