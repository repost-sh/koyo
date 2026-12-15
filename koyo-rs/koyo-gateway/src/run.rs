//! The daemon's life: it claims its folder, takes its key, pool, records, contents and settings,
//! looks for the network and listens there, listens on the containers' doors its folder records,
//! and only then answers on its local socket and its hosts socket and says it's ready, follows the network's changes and, on a Mac, the power
//! source's, feeds its state to the local clients following it and the records to those
//! following them, keeps a connection to each of the pool's hosts, fetches again the contents a
//! fetch stopped short of, and stops on a signal, when asked, or once removed. On no network, as
//! a client starts it while remote access is off, it does all of this but look for the network,
//! listen, call and keep the Mac awake. Stopped, it takes the signals that stop a process as any
//! process does, so what its service manager does to its job once it stopped, a removed
//! gateway's boot-out among them, ends the process.

use std::io::{self, Read as _, Write as _};
use std::os::fd::AsRawFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use crossbeam_channel::{Receiver, Sender, select};
use koyo_daemon::Stopping;
use koyo_daemon::spawn;
use koyo_gateway_control::{GatewayDir, Pool, Records, Signer as _, pool_file};
use koyo_pool_api::local::Listening;
use koyo_proto::gateway::v1::gateway_service_server::GatewayServiceServer;
use koyo_rpc::Origin;
use koyo_rpc::serve::{ENDS_WITHIN, Server};
use koyo_rpc::tls::Identity;
use tonic::service::Routes;

use crate::Ended;
use crate::accounts::Given;
#[cfg(target_os = "macos")]
use crate::awake;
use crate::config::Config;
use crate::contents::Store;
use crate::doors::Doors;
use crate::fetch::{self, RESUME_EVERY};
use crate::front::out::Out;
use crate::front::tls::Door;
use crate::front::hosts;
use crate::gateway::{Event, Gateway, Kept, Machine};
use crate::key;
use crate::net::{self, Place};
use crate::served::local::Local;
use crate::settings::Settings;
use crate::updating::Updater;
use crate::{feed, following, harnesses, readings, record_files};

/// Runs the daemon until it stops, updating this host with `updater` when a member asks, and
/// says how it ended.
pub fn run(config: Config, updater: Option<Box<dyn Updater>>) -> io::Result<Ended> {
    koyo_daemon::logfile::init(
        (!config.foreground).then(|| config.dir.log()).as_deref(),
        "koyo-gateway",
    )?;
    log::info!(
        "========== koyo-gateway, Koyo {} in {} ==========",
        config.build,
        config.dir.root().display()
    );
    let about = format!("release {}\n", config.build.release);
    let daemon = koyo_gateway_control::local::DAEMON_VERSION;
    let claimed = koyo_daemon::claim(&config.dir.daemon(), "koyo-gateway", (daemon, &about))?;
    let hosts = claimed.listen_on(&config.dir.hosts())?;
    let (key, made) = key::load_or_make(&config.dir.key())?;
    let identity = Identity::from_pkcs8(key.pkcs8())?;
    let (pool, mut records) = if made {
        log::info!("made this device's key: {}", key.device());
        (Pool::default(), Records::default())
    } else {
        kept(&config.dir)?
    };
    records.keep(&|device| pool.is_member(device));
    let contents = Store::open(config.dir.contents(), &records)?;
    let settings = Settings::load(&config.dir)?;
    let network = config.network.map(net::open);
    #[cfg(target_os = "macos")]
    let stay_awake = match network {
        Some(_) => {
            let stay_awake = Arc::new(awake::StayAwake::new(&config.dir, settings));
            awake::follow_power(&stay_awake)?;
            Some(stay_awake)
        }
        None => None,
    };
    #[cfg(target_os = "linux")]
    let stay_awake = None;
    let (events, inbox) = crossbeam_channel::unbounded();
    let gateway = Gateway::new(
        config,
        settings.port,
        (key, identity),
        network,
        Kept {
            pool,
            records,
            contents,
        },
        Machine {
            stay_awake,
            updater,
        },
        events.clone(),
    );
    spawn("gateway-feed", {
        let gateway = Arc::clone(&gateway);
        move || feed::run(&gateway)
    })?;
    spawn("gateway-following", {
        let gateway = Arc::clone(&gateway);
        move || following::run(&gateway)
    })?;
    gateway.see_self(None);
    let given = Given::new(&gateway.config.dir);
    given.follow(&gateway)?;
    readings::start(&gateway)?;
    spawn("gateway-login", {
        let gateway = Arc::clone(&gateway);
        move || in_login(&gateway)
    })?;
    install_signals(events.clone())?;
    if let Some(network) = &gateway.network {
        network.watch(Box::new(move || {
            let _ = events.send(Event::NetworkChanged);
        }))?;
    }
    let (stopper, stopping) = koyo_daemon::stopper()?;
    let (mut listener, server) = open(&gateway, (claimed.listener.try_clone()?, hosts), stopping)?;
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", gateway.config.dir.socket().display());
    let _ = stdout.flush();

    let ended = follow(&gateway, &inbox, &mut listener);

    given.stop();
    stopper.stop();
    if let Some(door) = listener.door.take() {
        door.stop();
    }
    gateway.doors.stop();
    gateway.out.stop();
    server.stop_within(ENDS_WITHIN);
    SIGNAL_FD.store(-1, Ordering::Relaxed);
    // SAFETY: `signal` takes a signal number and the system's own `SIG_DFL`, and touches no
    // memory of this process's.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::signal(libc::SIGINT, libc::SIG_DFL);
    }
    let _ = std::fs::remove_file(gateway.config.dir.socket());
    let _ = std::fs::remove_file(gateway.config.dir.hosts());
    drop(claimed);
    log::info!("stopped");
    Ok(ended)
}

/// Opens the daemon to its callers: listens where the network is, then serves the local socket
/// `local` and the hosts socket `hosts` until `stopping`. So a local caller is answered only
/// once the gateway has looked for the network and listened there if it could, and where it says
/// it listens is where it found it: [`Listening::Absent`] means it looked and the network isn't
/// there. One that connects sooner waits in the socket's backlog.
fn open(
    gateway: &Arc<Gateway>,
    (local, hosts): (UnixListener, UnixListener),
    stopping: Stopping,
) -> io::Result<(Listener, Server<Origin>)> {
    let mut listener = Listener::default();
    listener.relocate(gateway);
    koyo_rpc::runtime()?.block_on(Doors::reopen(gateway));
    let routes = Routes::new(GatewayServiceServer::new(Local {
        gateway: Arc::clone(gateway),
    }));
    let server = Server::start(move |_: &Origin| routes.clone())?;
    let stopping = Arc::new(stopping);
    spawn("gateway-hosts", {
        let (gateway, stopping) = (Arc::clone(gateway), Arc::clone(&stopping));
        move || koyo_daemon::serve(&hosts, &stopping, |stream| hosts::serve(&gateway, stream))
    })?;
    spawn("gateway-local", {
        let accepted = server.accepted().clone();
        move || {
            koyo_daemon::serve(&local, &stopping, |stream| {
                if let Err(error) = accepted.hand(stream, Origin::Here) {
                    log::warn!("couldn't serve a local connection: {error}");
                }
            });
        }
    })?;
    Ok((listener, server))
}

/// Follows events until one stops the daemon, and says which. Meanwhile, every
/// [`RESUME_EVERY`], it fetches again what a fetch stopped short of.
fn follow(gateway: &Arc<Gateway>, inbox: &Receiver<Event>, listener: &mut Listener) -> Ended {
    let resuming = crossbeam_channel::tick(RESUME_EVERY);
    loop {
        select! {
            recv(inbox) -> event => match event {
                Ok(Event::NetworkChanged) => listener.relocate(gateway),
                Ok(Event::Stop) => {
                    log::info!("stopping");
                    return Ended::Stopped;
                }
                Ok(Event::Removed) => {
                    log::info!("stopping: removed from the pool");
                    return Ended::Removed(gateway.config.dir.clone());
                }
                Err(_) => return Ended::Stopped,
            },
            recv(resuming) -> _ => fetch::resume(gateway),
        }
    }
}

/// Where the gateway listens on the network, if anywhere.
#[derive(Default)]
struct Listener {
    place: Option<Place>,
    door: Option<Door>,
}

impl Listener {
    /// Listens where the network is now: starts when it appears, stops when it goes, moves
    /// when its place changes, and tries again where listening failed. On none, nowhere.
    fn relocate(&mut self, gateway: &Arc<Gateway>) {
        let Some(network) = &gateway.network else {
            return;
        };
        let place = match network.locate() {
            Ok(place) => place,
            Err(error) => {
                log::error!("couldn't read the system's interfaces: {error}");
                return;
            }
        };
        if place == self.place && (place.is_none() || self.door.is_some()) {
            return;
        }
        if let Some(door) = self.door.take() {
            door.stop();
        }
        self.place.clone_from(&place);
        let Some(place) = place else {
            log::info!("the network's interface isn't there: listening nowhere");
            gateway.set_listening(Listening::Absent);
            return;
        };
        let started = network
            .listen(&place, gateway.port)
            .and_then(|listeners| Door::start(gateway, listeners));
        match started {
            Ok(door) => {
                let addresses = door.addresses.clone();
                log::info!("listening on {addresses:?}");
                gateway.set_listening(Listening::At(addresses.clone()));
                self.door = Some(door);
                gateway.see_self(addresses.first().copied());
                Out::keep_all(gateway);
            }
            Err(error) => {
                log::error!("couldn't listen on {:?}: {error}", place.addresses);
                gateway.set_listening(Listening::Failed(error.to_string()));
            }
        }
    }
}

/// Reads the login environment of the user this process runs as, which may take a while, then
/// keeps the harnesses in it.
fn in_login(gateway: &Arc<Gateway>) {
    let login = match koyo_daemon::login::of_user() {
        Ok(login) => login,
        Err(error) => return log::error!("couldn't read the login environment: {error}"),
    };
    harnesses::start(gateway, &login);
}

/// The write end of the pipe signals wake the daemon through; the handler can't reach it
/// otherwise.
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_signal: libc::c_int) {
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: `write` is async-signal-safe; the buffer is a static byte and the
        // descriptor is the wake pipe's, open for as long as the daemon runs.
        unsafe { libc::write(fd, c"x".as_ptr().cast(), 1) };
    }
}

/// SIGTERM and SIGINT stop the daemon; SIGHUP and SIGPIPE are ignored, since a closed
/// connection is seen on its socket and a lost controlling terminal means nothing here.
fn install_signals(events: Sender<Event>) -> io::Result<()> {
    let (wake, mut woken) = UnixStream::pair()?;
    SIGNAL_FD.store(wake.as_raw_fd(), Ordering::Relaxed);
    spawn("gateway-signals", move || {
        let _wake = wake;
        let mut byte = [0u8; 1];
        while woken.read(&mut byte).is_ok_and(|read| read > 0) {
            log::info!("stopping on a signal");
            let _ = events.send(Event::Stop);
        }
    })?;
    let handler: extern "C" fn(libc::c_int) = on_signal;
    let handler = handler as libc::sighandler_t;
    // SAFETY: installing handlers with plain `signal`; the handler only writes to a pipe.
    unsafe {
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    Ok(())
}

#[cfg(test)]
mod tests;

/// The pool and its records this device kept. A pool's file of an earlier format is one this
/// build doesn't hold: the device left that pool, and starts in none, with no records of it.
fn kept(dir: &GatewayDir) -> io::Result<(Pool, Records)> {
    match pool_file::load(&dir.pool())? {
        pool_file::Kept::Pool(pool) => Ok((pool, record_files::load(&dir.records())?)),
        pool_file::Kept::Earlier(aside) => {
            log::warn!(
                "the pool's file is from before entries signed their build, so this device left \
                 that pool and starts in none, to join it again; the file is kept as {}",
                aside.display()
            );
            Ok((Pool::default(), Records::default()))
        }
    }
}
