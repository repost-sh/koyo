//! The daemon's life: it claims its folder, takes its key, pool, records, contents and settings,
//! looks for the network and listens there, and only then answers on its local socket and says
//! it's ready, follows the network's changes and, on a Mac, the power source's, feeds its state
//! to the local clients watching it and the records to those following them, beats on every
//! control connection, calls the hosts it has none to and fetches again the contents a fetch
//! stopped short of, and stops on a signal, when asked, or once removed. On no network, as a
//! client starts it while remote access is off, it does all of this but look for the network,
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
use koyo_gateway_control::{ControlMessage, Listening, Pool, Records, Signer as _, kept};

use crate::Ended;
use crate::accounts::Given;
#[cfg(target_os = "macos")]
use crate::awake;
use crate::config::Config;
use crate::contents::Store;
use crate::gateway::{Event, Gateway, Kept, Machine};
use crate::{dialer, feed, fetch, following, harnesses, readings, record_files};
use crate::inbound::Acceptor;
use crate::key;
use crate::local;
use crate::net::{self, Place};
use crate::settings::Settings;
use crate::updating::Updater;

/// Runs the daemon until it stops, updating this host with `updater` when a member asks, and
/// says how it ended.
pub fn run(config: Config, updater: Option<Box<dyn Updater>>) -> io::Result<Ended> {
    koyo_daemon::logfile::init(
        (!config.foreground).then(|| config.dir.log()).as_deref(),
        "koyo-gateway",
    )?;
    log::info!(
        "========== koyo-gateway, Koyo {} in {} ==========",
        config.release,
        config.dir.root().display()
    );
    let build = format!(
        "daemon {}\nrelease {}\n",
        koyo_gateway_control::protocol::DAEMON_VERSION,
        config.release
    );
    let claimed = koyo_daemon::claim(&config.dir.daemon(), "koyo-gateway", &build)?;
    let (key, made) = key::load_or_make(&config.dir.key())?;
    let (pool, mut records) = if made {
        log::info!("made this device's key: {}", key.device());
        (Pool::default(), Records::default())
    } else {
        let pool: Pool = kept::load(&config.dir.pool())?;
        (pool, record_files::load(&config.dir.records())?)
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
        key,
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
    let mut listener = open(&gateway, claimed.listener.try_clone()?, stopping)?;
    let mut stdout = io::stdout();
    let _ = writeln!(stdout, "ready {}", gateway.config.dir.socket().display());
    let _ = stdout.flush();

    let ended = follow(&gateway, &inbox, &mut listener);

    given.stop();
    stopper.stop();
    if let Some(acceptor) = listener.acceptor.take() {
        acceptor.stop();
    }
    SIGNAL_FD.store(-1, Ordering::Relaxed);
    // SAFETY: `signal` takes a signal number and the system's own `SIG_DFL`, and touches no
    // memory of this process's.
    unsafe {
        libc::signal(libc::SIGTERM, libc::SIG_DFL);
        libc::signal(libc::SIGINT, libc::SIG_DFL);
    }
    let _ = std::fs::remove_file(gateway.config.dir.socket());
    drop(claimed);
    log::info!("stopped");
    Ok(ended)
}

/// Opens the daemon to its callers: listens where the network is, then serves the local socket
/// `local` until `stopping`. So a local caller is answered only once the gateway has looked for
/// the network and listened there if it could, and where it says it listens is where it found
/// it: [`Listening::Absent`] means it looked and the network isn't there. One that connects
/// sooner waits in the socket's backlog.
fn open(gateway: &Arc<Gateway>, local: UnixListener, stopping: Stopping) -> io::Result<Listener> {
    let mut listener = Listener::default();
    listener.relocate(gateway);
    spawn("gateway-local", {
        let gateway = Arc::clone(gateway);
        move || koyo_daemon::serve(&local, &stopping, |stream| serve_local(&gateway, stream))
    })?;
    Ok(listener)
}

/// Follows events until one stops the daemon, and says which. Meanwhile it beats on every
/// control connection each heartbeat, and every second one calls the hosts with none and fetches
/// again what a fetch stopped short of.
fn follow(gateway: &Arc<Gateway>, inbox: &Receiver<Event>, listener: &mut Listener) -> Ended {
    let heartbeat = crossbeam_channel::tick(gateway.config.heartbeat);
    let mut beats = 0u64;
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
            recv(heartbeat) -> _ => {
                gateway.links.send_all(&ControlMessage::Beat, None);
                beats += 1;
                if beats.is_multiple_of(2) {
                    dialer::keep_links(gateway);
                    fetch::resume(gateway);
                }
            }
        }
    }
}

/// Where the gateway listens on the network, if anywhere.
#[derive(Default)]
struct Listener {
    place: Option<Place>,
    acceptor: Option<Acceptor>,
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
        if place == self.place && (place.is_none() || self.acceptor.is_some()) {
            return;
        }
        if let Some(acceptor) = self.acceptor.take() {
            acceptor.stop();
        }
        self.place.clone_from(&place);
        let Some(place) = place else {
            log::info!("the network's interface isn't there: listening nowhere");
            gateway.set_listening(Listening::Absent);
            return;
        };
        let started = network
            .listen(&place, gateway.port)
            .and_then(|listeners| Acceptor::start(gateway, listeners));
        match started {
            Ok(acceptor) => {
                let addresses = acceptor.addresses.clone();
                log::info!("listening on {addresses:?}");
                gateway.set_listening(Listening::At(addresses.clone()));
                self.acceptor = Some(acceptor);
                gateway.see_self(addresses.first().copied());
                dialer::keep_links(gateway);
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

/// Serves a local connection of this user's on a thread of its own.
fn serve_local(gateway: &Arc<Gateway>, stream: UnixStream) {
    let serving = Arc::clone(gateway);
    if let Err(error) = spawn("gateway-local-client", move || {
        local::serve(&serving, &stream);
    }) {
        log::error!("couldn't start a thread for a local connection: {error}");
    }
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
