//! The service's life: it claims its folder, its build written beside its socket before it
//! listens, for a client to read before it says a word to it
//! (`koyo_workspace_control::OwnWorkspace`); reads what it keeps and the host's facts; hands each
//! connection its socket takes to its gRPC server (`rpc`); and stops on a signal, its listener
//! closed at once, its worktrees' containers' keepers standing aside first.

use std::io::{self, Write as _};
use std::path::PathBuf;

use koyo_place::Layout;
use koyo_rpc::Origin;
use koyo_rpc::serve::ENDS_WITHIN;

use crate::agents::Agents;
use crate::cloud;
use crate::config::Config;
use crate::host::Host;
use crate::rpc;
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// Runs the service until it stops.
pub fn run(config: Config) -> io::Result<()> {
    koyo_daemon::logfile::init(
        (!config.foreground).then(|| config.dir.log()).as_deref(),
        "koyo-workspaced",
    )?;
    log::info!(
        "========== koyo-workspaced, Koyo {} in {} ==========",
        config.release,
        config.dir.root().display()
    );
    let about = format!("release {}\n", config.release);
    let claimed = koyo_daemon::claim(
        &config.dir.daemon(),
        "koyo-workspaced",
        (koyo_workspace_control::DAEMON_VERSION, &about),
    )?;
    let host = Host::read(&config.dir).map_err(io::Error::other)?;
    let store = Store::load(&config.dir)?;
    log::info!("{} projects", store.projects().count());
    let (stopper, stopping) = koyo_daemon::stopper()?;
    stopper.stop_on_signals()?;
    let reach = Reach {
        terminals: Terminals::new(config.terminals, config.release.clone()),
        agents: Agents::new(config.agents, config.release.clone()),
        gateway: config.gateway,
        incus: config.incus,
        meminfo: PathBuf::from(cloud::MEMINFO),
        layout: Layout::server(),
        own: config.own,
    };
    let service = Service::new(config.release, host, store, reach)?;
    let server = rpc::server(&service)?;
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", config.dir.socket().display());
    let _ = stdout.flush();

    koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
        if let Err(error) = server.accepted().hand(stream, Origin::Here) {
            log::warn!("couldn't serve a connection: {error}");
        }
    });
    let claimed = claimed.close();

    log::info!("stopping on a signal");
    service.stop();
    server.stop_within(ENDS_WITHIN);
    let _ = std::fs::remove_file(config.dir.socket());
    drop(claimed);
    log::info!("stopped");
    Ok(())
}
