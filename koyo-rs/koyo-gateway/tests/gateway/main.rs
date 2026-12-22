//! The gateway end to end: gateways on loopback, each a process of its own with its own folder
//! and port, worked through their own sockets as the app works its own (`local`), the pool's
//! records among it; devices of the tests' own that speak the front door by hand, as a phone
//! does or as nothing should (`by_hand`); and a member whose gateway is the test's own (`fake`).
//! No Tailscale, and no network beyond 127.0.0.1. Each gateway's folder is under the checkout's
//! `target/`.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod accounts;
mod app_starts;
mod awake;
mod by_hand;
mod codes;
mod door;
mod doors;
mod entries;
mod fake;
mod feed;
mod handshakes;
mod harnesses;
mod hosts;
mod keepalive;
mod listening;
mod local;
mod pool;
mod records;
mod rejoin;
mod removal;
mod systems;
mod update;
mod versions;

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use koyo_gateway_control::{Build, DeviceId, GatewayDir, Release, Secret};
use koyo_pool_api::local::{Code, Listening, Member, Snapshot, Status};

use self::local::{Client, Joined};

/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(20);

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
    /// The socket each package's calls are passed on to.
    forwards: Vec<(&'static str, PathBuf)>,
    /// Its keepalive, when the test sets one.
    keepalive: Option<Duration>,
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
            forwards: Vec::new(),
            keepalive: None,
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

    /// A gateway passing members' calls of `package` on to a socket of the test's own.
    fn forwarding(name: &'static str, package: &'static str) -> (Host, FakeService) {
        let mut host = Host::new(name);
        let socket = host.root.join("daemon.forwarded.sock");
        let service = FakeService::at(&socket);
        host.forwards.push((package, socket));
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
        command.args(["--network", self.network, "--name", self.name]);
        if let Some(keepalive) = self.keepalive {
            command.args(["--keepalive", &keepalive.as_millis().to_string()]);
        }
        for (package, socket) in &self.forwards {
            command
                .arg("--forward")
                .arg(format!("{package}={}", socket.display()));
        }
        command
    }

    /// Stops the gateway as its clients do (`koyo_gateway_control::own::stop`), and returns once
    /// nothing listens on its socket.
    fn stop(&self) {
        koyo_gateway_control::own::stop(&self.dir).unwrap();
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

/// Stops the gateway as its clients do, whatever it's doing: one that stops of its own as the
/// test ends, as a gateway removed from its pool does, is let go of its lock all the same.
impl Drop for Host {
    fn drop(&mut self) {
        let _ = koyo_gateway_control::own::stop(&self.dir);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A daemon's forwarded socket, whose connections the test takes as they come.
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

    /// The next connection the gateway made to the daemon.
    fn next(&self) -> UnixStream {
        self.accepted
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("no connection reached the daemon: {error}"))
    }
}

/// The release the test's own devices say they came with.
fn release() -> Release {
    "test".parse().unwrap()
}

/// The build the tests' devices run: [`release`], made from the commit the checkout is at.
fn build() -> Build {
    Build {
        release: release(),
        commit: env!("KOYO_COMMIT").parse().unwrap(),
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
        let snapshots = host.client().watch().unwrap();
        let first = snapshots.recv_timeout(WAIT).unwrap();
        Feed {
            snapshots,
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
