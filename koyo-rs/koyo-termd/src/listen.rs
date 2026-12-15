//! The daemon's life: it claims its folder, accepts connections on its own socket, on its
//! forwarded socket, where the gateway passes the pool's devices' calls, and on `contained.sock`
//! (`contained`), each socket on the loop every daemon of the app's shares (`koyo_daemon::serve`),
//! and hands each to its gRPC server with the socket it came on, which serves it with a `service`
//! made for that socket; writes its registry out now and then; and stops on a signal or when
//! asked, taking its programs with it.

use std::io::{self, Write as _};
use std::sync::Arc;
use std::time::Duration;

use koyo_daemon::service::Readiness;
use koyo_daemon::spawn;
use koyo_rpc::serve::{ENDS_WITHIN, Server};
use koyo_rpc::{Accepted, Origin};
use tonic::service::Routes;
use koyo_term_control::{DAEMON_VERSION, TermDir};

use crate::claim;
use crate::contained;
use crate::host::Host;
use crate::registry::Registry;
use crate::server::Daemon;
use crate::service;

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
    let forwarded = claimed.listen_forwarded(&dir.daemon())?;
    let held = contained::listen(&dir)?;
    let registry = Registry::load(dir.registry());
    log::info!(
        "{} terminals remembered from before",
        registry.iter().count()
    );
    let (stopper, stopping) = koyo_daemon::stopper()?;
    stopper.stop_on_signals()?;
    let accepting = stopper.clone();
    let daemon = Arc::new(Daemon::new(dir, registry, stopper, host));
    let serving = Arc::clone(&daemon);
    let server = Server::start(move |origin: &Origin| {
        Routes::new(service::service(Arc::clone(&serving), origin.clone()))
    })?;
    let accepted = server.accepted();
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
                    hold(&daemon, accepted, stream);
                });
                accepting.stop();
            })?;
        std::thread::Builder::new()
            .name("termd-forwarded".into())
            .spawn_scoped(scope, || {
                koyo_daemon::serve(&forwarded, &stopping, |stream| {
                    if let Err(error) = accepted.hand(stream, Origin::Forwarded) {
                        log::warn!("couldn't serve a forwarded connection: {error}");
                    }
                });
                accepting.stop();
            })?;
        koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
            if let Err(error) = accepted.hand(stream, Origin::Here) {
                log::warn!("couldn't serve a connection: {error}");
            }
        });
        accepting.stop();
        io::Result::Ok(())
    })?;
    let claimed = claimed.close();
    drop((held, forwarded));

    if daemon.is_stopping() {
        log::info!("shutting down");
    } else {
        log::info!("stopping on a signal");
    }
    daemon.finish();
    server.stop_within(ENDS_WITHIN);
    daemon.persist();
    let _ = std::fs::remove_file(daemon.dir.socket());
    let _ = std::fs::remove_file(daemon.dir.contained());
    let _ = std::fs::remove_file(daemon.dir.daemon().forwarded());
    drop(claimed);
    Ok(())
}

/// Takes `stream`, a connection `contained.sock` took, on a thread of its own, where the agent
/// host's line is read before it's handed to the server.
fn hold(daemon: &Arc<Daemon>, accepted: &Accepted<Origin>, stream: std::os::unix::net::UnixStream) {
    let (daemon, accepted) = (Arc::clone(daemon), accepted.clone());
    if let Err(error) = spawn("termd-contained-line", move || {
        contained::accept(&daemon, &accepted, stream);
    }) {
        log::error!("couldn't start a thread for a connection to contained.sock: {error}");
    }
}

fn housekeeping(daemon: &Daemon) {
    while !daemon.is_stopping() {
        std::thread::park_timeout(PERSIST_EVERY);
        daemon.persist();
    }
}

