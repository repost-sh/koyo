//! The daemon's life: it claims its folder, accepts connections on its own socket and on
//! `contained.sock` (`contained`), each socket on the loop every daemon of the app's shares
//! (`koyo_daemon::serve`) and each connection on a thread of its own, writes its registry out
//! now and then, and stops on a signal or when asked, taking its programs with it.
//! `docs/terminals.md` 5.1.

use std::io::{self, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use koyo_daemon::service::Readiness;
use koyo_daemon::spawn;
use koyo_term_control::{DAEMON_VERSION, TermDir};

use crate::claim;
use crate::connection;
use crate::contained::{self, TermReach};
use crate::host::Host;
use crate::registry::Registry;
use crate::server::Daemon;

/// How often the registry is written out when something changed.
const PERSIST_EVERY: Duration = Duration::from_secs(30);

/// Runs the daemon of `host` in `dir` until it's asked to stop, saying it's ready once it listens
/// on its standard output, for a client that started it, and with `readiness`, to a service
/// manager that started it.
pub fn run(
    dir: TermDir,
    (foreground, readiness): (bool, &Readiness),
    host: Host,
) -> io::Result<()> {
    koyo_daemon::logfile::init((!foreground).then(|| dir.log()).as_deref(), "koyo-termd")?;
    log::info!(
        "========== koyo-termd {DAEMON_VERSION} of Koyo {} (ghostty {}) in {} ==========",
        host.release,
        koyo_term_engine::GHOSTTY_COMMIT,
        dir.root().display()
    );
    let claimed = claim::claim(&dir, host.release)?;
    let held = contained::listen(&dir)?;
    let registry = Registry::load(dir.registry());
    log::info!(
        "{} terminals remembered from before",
        registry.iter().count()
    );
    let (stopper, stopping) = koyo_daemon::stopper()?;
    stopper.stop_on_signals()?;
    let accepting = stopper.clone();
    let daemon = Arc::new(Daemon::new(dir, registry, stopper, host)?);
    spawn("termd-housekeeping", {
        let daemon = Arc::clone(&daemon);
        move || housekeeping(&daemon)
    })?;
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", daemon.dir.socket().display());
    let _ = stdout.flush();
    if let Err(error) = readiness.ready() {
        log::error!("couldn't tell the service manager it's ready: {error}");
    }

    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("termd-contained".into())
            .spawn_scoped(scope, || {
                koyo_daemon::serve(&held, &stopping, |stream| {
                    accept(&daemon, stream, contained::serve);
                });
                accepting.stop();
            })?;
        koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
            accept(&daemon, stream, |daemon, stream, id| {
                connection::serve(daemon, stream, id, TermReach::Daemon);
            });
        });
        accepting.stop();
        io::Result::Ok(())
    })?;

    if daemon.is_stopping() {
        log::info!("shutting down");
    } else {
        log::info!("stopping on a signal");
    }
    daemon.finish();
    daemon.persist();
    let _ = std::fs::remove_file(daemon.dir.socket());
    let _ = std::fs::remove_file(daemon.dir.contained());
    drop(claimed);
    Ok(())
}

/// Serves `stream`, a connection one of the daemon's sockets took, with `serve` on a thread of
/// its own.
fn accept(daemon: &Arc<Daemon>, stream: UnixStream, serve: fn(&Arc<Daemon>, UnixStream, u32)) {
    let id = daemon.next_client_id();
    let serving = Arc::clone(daemon);
    if let Err(error) = spawn(&format!("termd-client-{id}"), move || {
        serve(&serving, stream, id);
    }) {
        log::error!("couldn't start a thread for client {id}: {error}");
    }
}

fn housekeeping(daemon: &Daemon) {
    while !daemon.is_stopping() {
        std::thread::park_timeout(PERSIST_EVERY);
        daemon.persist();
    }
}

