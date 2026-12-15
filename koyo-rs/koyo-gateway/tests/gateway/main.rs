//! The gateway end to end (`docs/remote.md` 13): gateways on loopback, each a process of its own
//! with its own folder and port, worked through their local sockets as the app works its own,
//! the pool's records among it;
//! the phone's own core (`koyo_phone`) joining them, as an iPhone does; and devices of the tests'
//! own that speak the wire by hand (`by_hand`). No Tailscale, and no network beyond 127.0.0.1.
//! Each gateway's folder, and each phone's, is under the checkout's `target/`.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod accounts;
mod app;
mod awake;
mod by_hand;
mod callers;
mod codes;
mod duel;
mod entries;
mod feed;
mod forwarding;
mod harnesses;
mod heartbeat;
mod keys;
mod listening;
mod own;
mod phone;
mod pool;
mod records;
mod rejoin;
mod systems;
mod versions;
mod wire;

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{Read as _, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use koyo_gateway_control::{
    Admission, Build, Client, Code, ControlMessage, DeviceId, Dialed, GatewayDir, Joined,
    Listening, Member, Release, Secret, Service, Signer as _, Snapshot, Status, framing,
};

/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(20);
/// The gateways' heartbeat: a peer silent for three of them is gone.
const HEARTBEAT: Duration = Duration::from_millis(250);
/// A heartbeat no test lasts two of. A gateway calls the hosts it has no link to every two
/// beats, so gateways that beat this slowly never call one another on their own: each call
/// between them is one a test's step makes, and a link dropped stays dropped.
const STILL: Duration = Duration::from_secs(600);

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A folder of its own for `name`, under the checkout, empty. A Unix socket's path holds about a
/// hundred bytes and the checkout's takes most of them, so the folder goes by a few digits of a
/// hash.
fn scratch(name: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        name,
    )
        .hash(&mut hasher);
    let root = Path::new(env!("KOYO_TARGET_DIR"))
        .join("tg")
        .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::canonicalize(&root).unwrap()
}

/// A gateway on loopback, in a folder of its own under the checkout, with a home of its own
/// there, stopped and its folder removed when dropped.
struct Host {
    name: &'static str,
    root: PathBuf,
    dir: GatewayDir,
    services: Vec<(Service, PathBuf)>,
    heartbeat: Duration,
    /// What its home's login profile sets, after the `PATH` ([`login_home`]).
    profile: String,
    /// The network it's on: loopback, or none, as a client starts it while remote access is off.
    network: &'static str,
}

impl Host {
    fn new(name: &'static str) -> Host {
        let root = scratch(name);
        Host {
            name,
            dir: GatewayDir::at(root.join("gateway")),
            root,
            services: Vec::new(),
            heartbeat: HEARTBEAT,
            profile: String::new(),
            network: "loopback",
        }
    }

    /// A gateway on no network, as a client starts it while remote access is off.
    fn off(name: &'static str) -> Host {
        let mut host = Host::new(name);
        host.network = "none";
        host.launch(0);
        host
    }

    /// A gateway on a port the system picks.
    fn start(name: &'static str) -> Host {
        let host = Host::new(name);
        host.launch(0);
        host
    }

    /// A gateway on a port the system picks, beating [`STILL`].
    fn still(name: &'static str) -> Host {
        let mut host = Host::new(name);
        host.heartbeat = STILL;
        host.launch(0);
        host
    }

    /// A gateway offering its terminals: a fake service on a socket of its own.
    fn serving(name: &'static str) -> (Host, FakeService) {
        let mut host = Host::new(name);
        let socket = host.root.join("terminals.sock");
        let service = FakeService::at(&socket);
        host.services.push((Service::Terminals, socket));
        host.launch(0);
        (host, service)
    }

    fn launch(&self, port: u16) {
        self.launch_with(Command::new(env!("CARGO_BIN_EXE_koyo-gateway")), port);
    }

    /// Its home, `h` in its folder, where the harnesses' folders are, so that a gateway that
    /// keeps them keeps none of the person's.
    fn home(&self) -> PathBuf {
        self.root.join("h")
    }

    /// The gateway, started by `command`, which runs the gateway with the arguments it is given,
    /// as [`Host::told`] tells it.
    fn launch_with(&self, command: Command, port: u16) {
        koyo_daemon::start(&self.dir.daemon(), self.told(command, port)).unwrap();
    }

    /// `command`, which runs the gateway with the arguments it is given, told to run as this
    /// host: on `port` as its settings say, or on one the system picks for 0, on its own home,
    /// its login shell `sh`, which reads nothing of the person's ([`login_home`]).
    fn told(&self, mut command: Command, port: u16) -> Command {
        std::fs::create_dir_all(self.dir.root()).unwrap();
        let home = self.home();
        login_home(&home, &self.profile);
        command
            .env("HOME", &home)
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("GEMINI_CLI_HOME", &home)
            .env("SHELL", "/bin/sh")
            .env("PATH", "/usr/bin:/bin");
        let settings = self.dir.settings();
        let kept = std::fs::read_to_string(&settings).unwrap_or_else(|_| "{}".to_owned());
        let mut kept: serde_json::Value = serde_json::from_str(&kept).unwrap();
        kept["port"] = port.into();
        std::fs::write(&settings, kept.to_string()).unwrap();
        command
            .args(["--network", self.network, "--name", self.name])
            .args(["--heartbeat", &self.heartbeat.as_millis().to_string()]);
        for (service, socket) in &self.services {
            command
                .arg("--service")
                .arg(format!("{service}={}", socket.display()));
        }
        command
    }

    /// Stops the gateway, and returns once nothing listens on its socket.
    fn stop(&self) {
        let dir = self.dir.clone();
        koyo_daemon::stop(&self.dir.daemon(), move |_| {
            Client::connect(&dir).and_then(Client::stop).is_ok()
        })
        .unwrap();
    }

    fn is_running(&self) -> bool {
        koyo_daemon::connect(&self.dir.socket()).is_ok()
    }

    fn client(&self) -> Client {
        Client::connect(&self.dir).unwrap()
    }

    fn status(&self) -> Status {
        self.client().status().unwrap()
    }

    fn device(&self) -> DeviceId {
        self.status().device
    }

    fn address(&self) -> SocketAddr {
        match self.status().listening {
            Listening::At(addresses) => addresses[0],
            other => panic!("{} listens nowhere: {other:?}", self.name),
        }
    }

    fn members(&self) -> Vec<Member> {
        self.client().pool().unwrap()
    }

    fn member(&self, device: DeviceId) -> Option<Member> {
        self.members()
            .into_iter()
            .find(|member| member.device == device)
    }

    fn connected_to(&self, other: &Host) -> bool {
        self.member(other.device())
            .is_some_and(|member| member.connected)
    }

    /// Waits until this gateway and `other` each list the other connected.
    fn linked(&self, other: &Host) {
        wait_until("both connected", || {
            self.connected_to(other) && other.connected_to(self)
        });
    }

    /// A code for another device to join with.
    fn code(&self) -> Code {
        self.client().mint_code(Duration::from_secs(60)).unwrap()
    }

    /// Joins `other`'s pool with a code it shows, as Koyo's window joins: following no main
    /// machine.
    fn join(&self, other: &Host) -> Joined {
        let code = other.code();
        self.client().join(code.address, code.secret, false).unwrap()
    }

    /// Joins `other`'s pool with a code it shows, as a host's command line joins: following
    /// `other` as its main machine.
    fn follow(&self, other: &Host) -> Joined {
        let code = other.code();
        self.client().join(code.address, code.secret, true).unwrap()
    }

    /// Its data folder, whose `gateway` is the gateway's folder and whose `harnesses` Koyo's
    /// copies of the harnesses, on a host.
    fn data(&self) -> &Path {
        &self.root
    }
}

/// `host` in `main`'s pool, linked, following it as its main machine.
fn follows(host: &Host, main: &Host) {
    host.follow(main);
    main.linked(host);
}

/// Makes `home` one whose login shell's `PATH` is its own `bin`, where a test puts the programs
/// its gateway finds, then `tools`, which holds `env` alone, which the login shell prints its
/// environment with: nothing of the machine's, so neither a harness of the person's nor the
/// system's `curl` is found. Its login profile sets that, then what `profile` says.
fn login_home(home: &Path, profile: &str) {
    for dir in ["bin", "tools"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    let env = home.join("tools/env");
    if std::fs::symlink_metadata(&env).is_err() {
        std::os::unix::fs::symlink("/usr/bin/env", &env).unwrap();
    }
    let path = "PATH=\"$HOME/bin:$HOME/tools\"\nexport PATH\n";
    std::fs::write(home.join(".profile"), format!("{path}{profile}")).unwrap();
}

impl Drop for Host {
    fn drop(&mut self) {
        if self.is_running() {
            let dir = self.dir.clone();
            let _ = koyo_daemon::stop(&self.dir.daemon(), move |_| {
                Client::connect(&dir).and_then(Client::stop).is_ok()
            });
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A service's socket, whose connections the test takes as they come.
struct FakeService {
    accepted: Receiver<UnixStream>,
}

impl FakeService {
    fn at(socket: &Path) -> FakeService {
        let listener = koyo_daemon::bind(socket).unwrap();
        let (taken, accepted) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if taken.send(stream).is_err() {
                    return;
                }
            }
        });
        FakeService { accepted }
    }

    /// The next connection the gateway made to the service.
    fn next(&self) -> UnixStream {
        self.accepted
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("no connection reached the service: {error}"))
    }
}

/// The release the test's own devices say they came with.
fn release() -> Release {
    "test".parse().unwrap()
}

/// The build the tests' phones run: [`release`], made from the commit the checkout is at.
fn build() -> Build {
    Build {
        release: release(),
        commit: env!("KOYO_COMMIT").parse().unwrap(),
    }
}

/// A device beating on its control connection, as a phone that isn't suspended does, until
/// stopped or a beat can't be written.
struct Beating {
    on: Arc<AtomicBool>,
    thread: JoinHandle<bool>,
}

impl Beating {
    fn on(control: &TcpStream) -> Beating {
        let on = Arc::new(AtomicBool::new(true));
        let thread = std::thread::spawn({
            let on = Arc::clone(&on);
            let control = control.try_clone().unwrap();
            move || {
                while on.load(Ordering::Acquire) {
                    if framing::write(&control, &ControlMessage::Beat).is_err() {
                        return false;
                    }
                    std::thread::park_timeout(HEARTBEAT / 2);
                }
                true
            }
        });
        Beating { on, thread }
    }

    /// Whether it still beats, no beat having failed.
    fn is_running(&self) -> bool {
        !self.thread.is_finished()
    }

    /// Stops beating; whether every beat until then went out.
    fn stop(self) -> bool {
        self.on.store(false, Ordering::Release);
        self.thread.join().unwrap()
    }
}

/// A host's feed, read on a thread of its own so that a test waits for each snapshot with a
/// deadline.
struct Feed {
    snapshots: Receiver<Snapshot>,
    /// The latest snapshot read: the first, the whole state, until another comes.
    last: Snapshot,
}

impl Feed {
    fn of(host: &Host) -> Feed {
        let mut snapshots = host.client().watch().unwrap();
        let first = snapshots.next().unwrap().unwrap();
        let (sent, received) = channel();
        std::thread::spawn(move || {
            for snapshot in snapshots {
                if sent.send(snapshot.unwrap()).is_err() {
                    return;
                }
            }
        });
        Feed {
            snapshots: received,
            last: first,
        }
    }

    /// The next snapshot, which differs from the one before it: the feed sends one only for a
    /// change.
    fn next(&mut self, what: &str) -> &Snapshot {
        let next = self
            .snapshots
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("no snapshot for {what} within {WAIT:?}: {error}"));
        assert_ne!(
            next, self.last,
            "a snapshot came for {what} with nothing changed"
        );
        self.last = next;
        &self.last
    }

    /// Snapshots until one, the latest read included, where `condition` holds.
    fn until(&mut self, what: &str, condition: impl Fn(&Snapshot) -> bool) -> &Snapshot {
        while !condition(&self.last) {
            self.next(what);
        }
        &self.last
    }
}

/// `device` among the members `snapshot` lists.
fn member_in(snapshot: &Snapshot, device: DeviceId) -> Option<&Member> {
    snapshot
        .members
        .iter()
        .find(|member| member.device == device)
}

/// Checks every snapshot of each of `feeds` from the latest read until one lists a device that
/// joins `host` now: each shows its feed's peer connected.
fn never_dropped(host: &Host, feeds: &mut [(&mut Feed, DeviceId)]) {
    let marker = by_hand::Device::new();
    drop(marker.join(host));
    for (feed, peer) in feeds {
        loop {
            let connected = member_in(&feed.last, *peer).is_some_and(|member| member.connected);
            assert!(connected, "the peer shows dropped: {:?}", feed.last);
            if member_in(&feed.last, marker.device()).is_some() {
                break;
            }
            feed.next("the marker's join");
        }
    }
}

/// Whether the host admitted the call for its code, rather than as a member's.
fn joined_by_code(dialed: &Dialed) -> bool {
    matches!(dialed.admission, Admission::Joined(_))
}

/// A secret no code of `live` has.
fn wrong_secret(live: &[Secret]) -> Secret {
    ["0000 0000", "0000 0001", "0000 0002", "0000 0003"]
        .into_iter()
        .map(|typed| typed.parse().unwrap())
        .find(|wrong| !live.contains(wrong))
        .unwrap()
}

/// A loopback port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Sends a ping through `pipe` and reads it where it's served.
fn ping(pipe: &mut impl Write, served: &mut UnixStream) {
    pipe.write_all(b"ping").unwrap();
    let mut ping = [0u8; 4];
    served.read_exact(&mut ping).unwrap();
    assert_eq!(&ping, b"ping");
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "{what} didn't happen within {WAIT:?}"
        );
        std::thread::park_timeout(Duration::from_millis(20));
    }
}
