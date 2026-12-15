//! The service's life: it claims its folder, its build written beside its socket before it
//! listens, for a client to read before it says a word to it
//! (`koyo_workspace_control::OwnWorkspace`); reads what it keeps and the host's facts; hands each
//! connection its socket takes to its gRPC server (`rpc`), and each its forwarded socket takes,
//! where the gateway passes the pool's devices' calls, as forwarded; and stops on a signal, its
//! listeners closed at once, its worktrees' containers' keepers standing aside first.

use std::io::{self, Write as _};
use std::path::PathBuf;

use koyo_place::Layout;
use koyo_rpc::Origin;
use koyo_rpc::serve::ENDS_WITHIN;

use crate::editor::Install;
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
    let forwarded = claimed.listen_forwarded(&config.dir.daemon())?;
    let host = Host::read(&config.dir).map_err(io::Error::other)?;
    let store = Store::load(&config.dir)?;
    log::info!("{} projects", store.projects().count());
    let (stopper, stopping) = koyo_daemon::stopper()?;
    stopper.stop_on_signals()?;
    let editor = Install::of(&config.own.program);
    let reach = Reach {
        terminals: Terminals::new(config.terminals, config.release.clone()),
        agents: Agents::new(config.agents, config.release.clone()),
        gateway: config.gateway,
        incus: config.incus,
        meminfo: PathBuf::from(cloud::MEMINFO),
        layout: Layout::server(),
        own: config.own,
        editor,
    };
    let service = Service::new(config.release, host, store, reach)?;
    let server = rpc::server(&service)?;
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", config.dir.socket().display());
    let _ = stdout.flush();

    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("workspace-forwarded".into())
            .spawn_scoped(scope, || {
                koyo_daemon::serve(&forwarded, &stopping, |stream| {
                    if let Err(error) = server.accepted().hand(stream, Origin::Forwarded) {
                        log::warn!("couldn't serve a forwarded connection: {error}");
                    }
                });
                stopper.stop();
            })?;
        koyo_daemon::serve(&claimed.listener, &stopping, |stream| {
            if let Err(error) = server.accepted().hand(stream, Origin::Here) {
                log::warn!("couldn't serve a connection: {error}");
            }
        });
        stopper.stop();
        io::Result::Ok(())
    })?;
    let claimed = claimed.close();
    drop(forwarded);

    log::info!("stopping on a signal");
    service.stop();
    server.stop_within(ENDS_WITHIN);
    let _ = std::fs::remove_file(config.dir.socket());
    let _ = std::fs::remove_file(config.dir.daemon().forwarded());
    drop(claimed);
    log::info!("stopped");
    Ok(())
}
