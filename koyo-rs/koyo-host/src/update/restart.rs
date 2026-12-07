//! Restarting the daemons whose jobs remote access registers once an update put a version in
//! place (`docs/remote.md` 7.6), the gateway last, as it forwards to the others: from a process
//! none of them is, each waited for until it listens again ([`restart`]); from the gateway's own,
//! the other three so, and the gateway's own job handed back ([`restart_from_gateway`]), since
//! its restart ends that process.

use std::io;

use koyo_daemon::service::{self, Manager, OwnJob};
use koyo_gateway_control::update::{Daemon, Step};

use crate::blocking::Blocking;
use crate::daemons::{All, through_hang_up};

/// Restarts the daemons of `daemons` whose jobs `manager` has registered, the gateway last,
/// from a process none of them is, telling `step` each and waiting for each to listen again.
pub fn restart<M: Manager>(
    daemons: &All,
    manager: &M,
    step: &mut dyn FnMut(Step),
    may: Blocking<'_>,
) -> Result<(), String> {
    restart_each(daemons, manager, All::ALL.into_iter(), step, may)
}

/// What the gateway's own process restarts of an update: the daemons it forwards to whose jobs
/// `manager` has registered, telling `step` each and waiting for each to listen again; then,
/// when its own job is registered, the gateway, told to `step` too and handed back, for the
/// process to restart as its last act once it said what it must.
pub fn restart_from_gateway<M: Manager>(
    daemons: &All,
    manager: &M,
    step: &mut dyn FnMut(Step),
    may: Blocking<'_>,
) -> Result<Option<OwnJob>, String> {
    let forwarded_to = (All::ALL.into_iter()).filter(|daemon| *daemon != Daemon::Gateway);
    restart_each(daemons, manager, forwarded_to, step, may)?;
    let gateway = Daemon::Gateway;
    let dir = daemons.dir(gateway);
    if !service::registered(dir, manager).map_err(|error| cant_restart(gateway, &error))? {
        return Ok(None);
    }
    step(Step::Restarting(gateway));
    Ok(Some(OwnJob::of(dir)))
}

/// Restarts those of `which` whose jobs `manager` has registered, in turn, telling `step` each
/// and waiting for each to listen again, with the hang-up of the terminal this may run in held
/// off: the terminal daemon's restart ends it.
fn restart_each<M: Manager>(
    daemons: &All,
    manager: &M,
    which: impl Iterator<Item = Daemon>,
    step: &mut dyn FnMut(Step),
    _: Blocking<'_>,
) -> Result<(), String> {
    through_hang_up(|| {
        for daemon in which {
            let dir = daemons.dir(daemon);
            let failed = |error: io::Error| cant_restart(daemon, &error);
            if service::registered(dir, manager).map_err(failed)? {
                step(Step::Restarting(daemon));
                service::restart(dir, manager).map_err(failed)?;
            }
        }
        Ok(())
    })
}

/// Why `daemon` didn't restart, a sentence.
fn cant_restart(daemon: Daemon, error: &io::Error) -> String {
    format!("Koyo couldn't restart {}: {error}.", All::name(daemon))
}
