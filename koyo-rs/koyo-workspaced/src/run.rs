//! The service's life: it claims its folder, reads what it keeps and the host's facts, accepts
//! connections, each on a thread of its own, and stops on a signal, its worktrees' containers'
//! keepers standing aside first.

use std::io::{self, Write as _};
use std::path::PathBuf;

use koyo_place::Layout;

use crate::agents::Agents;
use crate::cloud;
use crate::config::Config;
use crate::connection;
use crate::host::Host;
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
    let build = format!(
        "daemon {}\nrelease {}\n",
        koyo_workspace_control::DAEMON_VERSION,
        config.release
    );
    let claimed = koyo_daemon::claim(&config.dir.daemon(), "koyo-workspaced", &build)?;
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
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", config.dir.socket().display());
    let _ = stdout.flush();

    let mut next = 0u64;
    koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
        next += 1;
        if let Err(error) = connection::spawn(&service, stream, next) {
            log::error!("couldn't start a thread for connection {next}: {error}");
        }
    });

    log::info!("stopping on a signal");
    service.stop();
    let _ = std::fs::remove_file(config.dir.socket());
    drop(claimed);
    log::info!("stopped");
    Ok(())
}
